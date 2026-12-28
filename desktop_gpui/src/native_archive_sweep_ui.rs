//! Automatically archive inactive workspaces using the Classic owner policy.
//! The server performs only guarded metadata updates, never destructive sleep.
use super::*;

#[derive(Default)]
pub(super) struct ArchiveSweepUi {
    busy: bool,
    last_sweep: Option<Instant>,
    observed_days: Option<u64>,
    status: String,
}

impl Workbench {
    pub(super) fn start_archive_sweep(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |owner,cx| loop {
            cx.background_executor().timer(Duration::from_secs(10)).await;
            if owner.update(cx, |view,cx| view.run_archive_sweep(false,cx)).is_err() { break; }
        }).detach();
    }

    fn archive_policy_days(&self) -> Option<u64> {
        if self.settings_shared_error.is_some() || !self.settings_native_profile_migrated { return None; }
        let days = self.native_settings.auto_archive_workspaces_after_days;
        (days <= 36_500).then_some(days)
    }

    fn run_archive_sweep(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(days) = self.archive_policy_days() else { return; };
        if self.archive_sweep_ui.observed_days != Some(days) {
            self.archive_sweep_ui.observed_days = Some(days);
            self.archive_sweep_ui.last_sweep = None;
        }
        if days == 0 {
            self.archive_sweep_ui.status = String::new();
            return;
        }
        if self.archive_sweep_ui.busy || self.worktree_busy || self.runtime_catalog_error.is_some()
            || self.detached_editor_window.is_some() { return; }
        if !force && self.archive_sweep_ui.last_sweep.is_some_and(|last| last.elapsed() < Duration::from_secs(3600)) { return; }
        let (Some(store),Some(bridge),Some(catalog)) = (self.session_store.clone(), self.runtime_bridge.clone(), self.runtime_catalog.clone()) else { return; };
        let active = self.model.root().to_path_buf();
        let Some(cutoff) = std::time::SystemTime::now().checked_sub(Duration::from_secs(days * 86400)) else { return; };
        let before_ms = chrono::Utc::now().timestamp_millis().saturating_sub((days * 86_400_000) as i64);
        let candidates: Vec<_> = catalog.workspaces.iter().filter(|w| {
            !w.is_archived && !w.is_pinned && w.path != active
                && catalog.projects.iter().any(|p| p.id == w.project_id && p.root != w.path)
                && catalog.workspace_updated_ms.get(&w.id).is_some_and(|at| *at <= before_ms)
        }).map(|w| (w.id.clone(),w.path.clone())).collect();
        self.archive_sweep_ui.busy = true;
        self.archive_sweep_ui.status = "Checking inactive workspaces…".into();
        cx.notify();
        cx.spawn(async move |owner,cx| {
            let eligible = cx.background_spawn(async move {
                candidates.into_iter().filter(|(_,path)| store.idle_archive_candidate(path,cutoff).unwrap_or(false)).collect::<Vec<_>>()
            }).await;
            // Revalidate the current view before sending the metadata-only CAS.
            let approved = owner.update(cx, |view,_| {
                if view.archive_policy_days() != Some(days) || view.worktree_busy
                    || view.runtime_catalog_error.is_some() || view.detached_editor_window.is_some() { return None; }
                let catalog = view.runtime_catalog.as_ref()?;
                Some(eligible.into_iter().filter(|(id,path)| {
                    path != view.model.root() && catalog.workspaces.iter().any(|w| &w.id == id && &w.path == path && !w.is_archived && !w.is_pinned)
                }).map(|(id,_)|id).collect::<Vec<_>>())
            }).ok().flatten();
            let result = if let Some(ids) = approved {
                cx.background_spawn(async move {
                    let mut archived = 0usize;
                    for batch in ids.chunks(32) { archived += bridge.archive_idle_workspaces(days,batch)?.len(); }
                    Ok::<usize,std::io::Error>(archived)
                }).await
            } else { Err(std::io::Error::other("Workspace selection or archive policy changed")) };
            let _ = owner.update(cx, |view,cx| {
                view.archive_sweep_ui.busy = false;
                view.archive_sweep_ui.last_sweep = Some(Instant::now());
                match result {
                    Ok(count) => {
                        view.archive_sweep_ui.status = format!("Archived {count} inactive workspace(s). Worktrees and tabs preserved.");
                        if count > 0 { view.refresh_project_tree(cx); }
                    }
                    Err(_) => {
                        view.archive_sweep_ui.status = "Idle archive unavailable; no destructive cleanup attempted.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_archive_sweep_setting(&self,cx:&mut Context<Self>)->gpui::AnyElement {
        let days = self.archive_policy_days();
        let locale = self.settings_menu_locale;
        let ready = days.is_some_and(|days|days>0) && !self.archive_sweep_ui.busy && !self.worktree_busy;
        let control = div().flex().items_center().gap_2()
            .child(div().text_sm().text_color(rgb(TEXT)).child(match days {
                Some(days) => format!("{days} {}", tr(locale, "days")),
                None => tr(locale, "Loading...").to_string(),
            }))
            .child(native_components::action_button("archive-sweep-now", tr(locale, "Check Now"), false, false)
                .disabled(!ready)
                .on_click(cx.listener(|view,_,_,cx| view.run_archive_sweep(true,cx))));
        native_settings_row::setting_row(
            tr(locale, "Auto-Archive After Inactivity"),
            tr(locale, "Days without activity before a workspace moves to the Archived section. Set to 0 to keep workspaces listed."),
            native_settings_row::CONTROL_WIDTH, control,
        )
            .child(native_settings_row::setting_note(tr(locale, "The number of days can be changed in Alera Classic.")))
            .when(!self.archive_sweep_ui.status.is_empty(), |row| row.child(
                native_settings_row::setting_note(tr_message(locale, &self.archive_sweep_ui.status))))
            .into_any_element()
    }
}
