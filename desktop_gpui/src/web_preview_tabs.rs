use alera_core::runtime::WorkspaceTabRecord;
use alera_core::web_preview::{web_preview_file, WebPreviewTarget, WEB_PREVIEW_TAB_KIND};
use chrono::{DateTime, Utc};
use serde_json::Value;

pub(super) fn target(tab: &WorkspaceTabRecord) -> Option<WebPreviewTarget> {
    (tab.kind == WEB_PREVIEW_TAB_KIND)
        .then(|| WebPreviewTarget::from_payload(&tab.payload))
        .flatten()
}

pub(super) fn title(target: &WebPreviewTarget) -> String {
    match target {
        WebPreviewTarget::File(path) => path
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(path)
            .to_owned(),
        WebPreviewTarget::Url(value) => url::Url::parse(value)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| "Web Preview".to_owned()),
    }
}

pub(super) fn file_default_browser_url(root: &Path, entry: &str) -> Option<String> {
    let resolved = web_preview_file(root, entry, entry)?;
    let resolved = dunce::canonicalize(resolved).ok()?;
    let html = resolved
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "html" | "htm"));
    if !html {
        return None;
    }
    url::Url::from_file_path(resolved)
        .ok()
        .map(|url| url.to_string())
}

pub(super) fn new_record(
    workspace_id: String,
    target: &WebPreviewTarget,
    now: DateTime<Utc>,
) -> WorkspaceTabRecord {
    WorkspaceTabRecord {
        id: uuid::Uuid::new_v4().to_string(),
        workspace_id,
        kind: WEB_PREVIEW_TAB_KIND.to_owned(),
        title: title(target),
        created_at: now,
        updated_at: now,
        payload: target.payload(),
    }
}

pub(super) fn retarget(
    tab: &WorkspaceTabRecord,
    next: &WebPreviewTarget,
    now: DateTime<Utc>,
) -> WorkspaceTabRecord {
    let mut updated = tab.clone();
    if target(tab).as_ref().is_some_and(|previous| tab.title == title(previous)) {
        updated.title = title(next);
    }
    let mut payload = tab.payload.as_object().cloned().unwrap_or_default();
    if let Some(next) = next.payload().as_object() {
        payload.extend(next.clone());
    }
    updated.payload = Value::Object(payload);
    updated.updated_at = now;
    updated
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    #[test]
    fn retarget_preserves_other_payload_fields_and_manual_titles() {
        let now = Utc.with_ymd_and_hms(2026, 12, 31, 12, 0, 0).unwrap();
        let mut tab = new_record(
            "workspace".into(),
            &WebPreviewTarget::url("https://old.example.test/page").unwrap(),
            now,
        );
        tab.payload["pinned"] = json!(true);
        tab.payload["other"] = json!({"kept": true});
        tab.title = "Pinned docs".into();
        let updated = retarget(
            &tab,
            &WebPreviewTarget::url("https://new.example.test/").unwrap(),
            now + chrono::Duration::seconds(1),
        );
        assert_eq!(updated.title, "Pinned docs");
        assert_eq!(updated.payload["pinned"], true);
        assert_eq!(updated.payload["other"]["kept"], true);
        assert_eq!(target(&updated), Some(WebPreviewTarget::url("https://new.example.test/").unwrap()));
    }

    #[test]
    fn automatic_titles_follow_the_page_target() {
        let now = Utc.with_ymd_and_hms(2026, 12, 31, 12, 0, 0).unwrap();
        let tab = new_record(
            "workspace".into(),
            &WebPreviewTarget::url("https://docs.example.test/guide").unwrap(),
            now,
        );
        let updated = retarget(
            &tab,
            &WebPreviewTarget::File("site/index.html".into()),
            now + chrono::Duration::seconds(1),
        );
        assert_eq!(updated.title, "index.html");
    }

    #[test]
    fn local_default_browser_url_uses_the_resolved_html_extension() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::write(root.join("index.html"), "<p>ok</p>").unwrap();
        std::fs::write(root.join("page.htm"), "<p>ok</p>").unwrap();
        std::fs::write(root.join("run.bat"), "echo unsafe").unwrap();
        assert!(file_default_browser_url(root, "index.html").is_some());
        assert!(file_default_browser_url(root, "page.htm").is_some());
        assert!(file_default_browser_url(root, "run.bat").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn local_default_browser_rejects_a_html_symlink_to_an_executable_file() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::write(root.join("payload.bin"), "not html").unwrap();
        std::os::unix::fs::symlink(root.join("payload.bin"), root.join("index.html")).unwrap();
        assert!(file_default_browser_url(root, "index.html").is_none());
    }
}

impl Workbench {
    pub(super) fn refresh_web_preview_tabs(&mut self, force: bool, cx: &mut Context<Self>) {
        let root = self.model.root().to_path_buf();
        if !force && self.web_preview_workspace_root.as_ref() == Some(&root) {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.web_preview_workspace_root = None;
            self.web_preview_workspace_id = None;
            self.web_preview_records.clear();
            self.web_preview_loading = false;
            self.web_preview_error = Some("Alera Host connection is unavailable".to_owned());
            return;
        };
        let generation = self.workspace_generation;
        self.web_preview_request = self.web_preview_request.wrapping_add(1);
        let request = self.web_preview_request;
        self.web_preview_workspace_root = Some(root.clone());
        self.web_preview_workspace_id = None;
        self.web_preview_records.clear();
        self.web_preview_loading = true;
        self.web_preview_error = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let workspaces = bridge.list_registered_workspaces()?;
                    let workspace_id = select_registered_host_workspace(&root, &workspaces)?;
                    let records = bridge.host_workspace_tabs(&workspace_id)?;
                    Ok::<_, std::io::Error>((workspace_id, records))
                })
                .await;
            view.update(cx, |view, cx| {
                if view.web_preview_request != request || view.workspace_generation != generation {
                    return;
                }
                view.web_preview_loading = false;
                match result {
                    Ok((workspace_id, records)) => {
                        view.web_preview_workspace_id = Some(workspace_id);
                        view.web_preview_records = records;
                        view.web_preview_error = None;
                        view.sync_mixed_tabs(cx);
                        view.apply_restored_mixed_panes(cx);
                    }
                    Err(error) => {
                        view.web_preview_workspace_root = None;
                        view.web_preview_workspace_id = None;
                        view.web_preview_records.clear();
                        view.web_preview_error = Some(tr(
                            view.settings_menu_locale,
                            if error.kind() == std::io::ErrorKind::Unsupported {
                                "This Alera Host version does not support web previews"
                            } else {
                                "Could not load web preview tabs from Alera Host"
                            },
                        ));
                        view.apply_restored_mixed_panes(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn web_preview_record(&self, id: &str) -> Option<&WorkspaceTabRecord> {
        self.web_preview_records
            .iter()
            .find(|record| record.kind == WEB_PREVIEW_TAB_KIND && record.id == id)
    }

    pub(super) fn web_preview_native_target(
        &self,
        id: &str,
    ) -> Option<native_web_preview_ui::Target> {
        let record = self.web_preview_record(id)?;
        Some(native_web_preview_ui::Target {
            id: record.id.clone(),
            root: self.model.root().to_path_buf(),
            page: target(record)?,
        })
    }

    pub(super) fn open_web_preview_prompt(
        &mut self,
        pane: PaneSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.uncover_workspace();
        self.global_agent_history_open = false;
        self.git_original_active = false;
        self.explorer_preview_active = false;
        self.center_view = CenterView::Editor;
        self.mixed_tab_context = None;
        self.mixed_panes.focus_pane(pane);
        self.web_preview_prompt_open = true;
        self.web_preview_prompt_pane = pane;
        self.web_preview_address_identity[match pane {
            PaneSlot::Primary => 0,
            PaneSlot::Secondary => 1,
        }] = None;
        let input = &self.web_preview_address_inputs[match pane {
            PaneSlot::Primary => 0,
            PaneSlot::Secondary => 1,
        }];
        input.update(cx, |input, cx| input.clear(cx));
        self.refresh_web_preview_tabs(true, cx);
        window.focus(&input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn sync_web_preview_address(
        &mut self,
        pane: PaneSlot,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let index = match pane {
            PaneSlot::Primary => 0,
            PaneSlot::Secondary => 1,
        };
        if self.web_preview_address_identity[index].as_deref() == Some(id) {
            return;
        }
        let Some(record) = self.web_preview_record(id) else {
            return;
        };
        let Some(target) = target(record) else {
            return;
        };
        let value = match target {
            WebPreviewTarget::File(path) | WebPreviewTarget::Url(path) => path,
        };
        self.web_preview_address_inputs[index].update(cx, |input, cx| {
            input.set_query(&value, cx);
        });
        self.web_preview_address_identity[index] = Some(id.to_owned());
    }

    pub(super) fn submit_web_preview_address(
        &mut self,
        pane: PaneSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = match pane {
            PaneSlot::Primary => 0,
            PaneSlot::Secondary => 1,
        };
        let value = self.web_preview_address_inputs[index].read(cx).query().trim().to_owned();
        let scheme_is_http = value
            .get(..7)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
            || value
                .get(..8)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
        let looks_like_html = Path::new(&value)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "html" | "htm"));
        let parsed = if scheme_is_http {
            serde_json::json!({"source":"url", "value":value})
        } else if looks_like_html {
            serde_json::json!({"source":"file", "value":value.replace('\\', "/")})
        } else if value.contains("://") {
            serde_json::Value::Null
        } else {
            serde_json::json!({"source":"url", "value":format!("https://{value}")})
        };
        let Some(next) = WebPreviewTarget::from_payload(&parsed) else {
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Enter a workspace HTML file or a valid HTTP or HTTPS address",
            ));
            cx.notify();
            return;
        };
        let existing_id = if self.web_preview_prompt_open {
            None
        } else {
            self.mixed_panes.active_in(pane).and_then(|active| match active {
                WorkbenchTabIdentity::WebPreview(id) => Some(id.clone()),
                _ => None,
            })
        };
        let Some(workspace_id) = self.web_preview_workspace_id.clone() else {
            self.refresh_web_preview_tabs(true, cx);
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Web preview needs an available Alera Host workspace",
            ));
            cx.notify();
            return;
        };
        let record = existing_id
            .as_deref()
            .and_then(|id| self.web_preview_record(id))
            .map(|record| retarget(record, &next, Utc::now()))
            .unwrap_or_else(|| new_record(workspace_id, &next, Utc::now()));
        self.web_preview_prompt_open = false;
        self.persist_web_preview_record(record, pane, cx);
        window.prevent_default();
    }

    pub(super) fn open_web_preview_file(
        &mut self,
        path: &Path,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(path) = dunce::canonicalize(path) else {
            return false;
        };
        if !path.starts_with(self.model.root()) {
            return false;
        }
        let Some(relative) = path
            .strip_prefix(self.model.root())
            .ok()
            .and_then(Path::to_str)
            .map(|path| path.replace('\\', "/"))
        else {
            return false;
        };
        let Some(target) = WebPreviewTarget::from_payload(&serde_json::json!({
            "source":"file",
            "value":relative,
        })) else {
            return false;
        };
        let Some(workspace_id) = self.web_preview_workspace_id.clone() else {
            self.refresh_web_preview_tabs(true, cx);
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Web preview needs an available Alera Host workspace",
            ));
            cx.notify();
            return true;
        };
        self.persist_web_preview_record(new_record(workspace_id, &target, Utc::now()), pane, cx);
        true
    }

    pub(super) fn open_web_preview_url(
        &mut self,
        url: &str,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(target) = WebPreviewTarget::from_payload(&serde_json::json!({
            "source":"url",
            "value":url,
        })) else {
            return false;
        };
        let Some(workspace_id) = self.web_preview_workspace_id.clone() else {
            self.refresh_web_preview_tabs(true, cx);
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Web preview needs an available Alera Host workspace",
            ));
            cx.notify();
            return true;
        };
        self.persist_web_preview_record(new_record(workspace_id, &target, Utc::now()), pane, cx);
        true
    }

    fn persist_web_preview_record(
        &mut self,
        record: WorkspaceTabRecord,
        pane: PaneSlot,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Alera Host connection is unavailable",
            ));
            return;
        };
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.host_workspace_tab_upsert(&record) })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                match result {
                    Ok(saved) => {
                        if let Some(existing) = view
                            .web_preview_records
                            .iter_mut()
                            .find(|existing| existing.id == saved.id)
                        {
                            *existing = saved.clone();
                        } else {
                            view.web_preview_records.push(saved.clone());
                        }
                        let identity = WorkbenchTabIdentity::WebPreview(saved.id.clone());
                        view.clear_dashboard_popup_state();
                        view.global_agent_maximized = false;
                        view.uncover_workspace();
                        view.global_agent_history_open = false;
                        view.git_original_active = false;
                        view.explorer_preview_active = false;
                        view.center_view = CenterView::Editor;
                        view.mixed_tab_context = None;
                        view.sync_mixed_tabs(cx);
                        view.mixed_panes.move_to(&identity, pane);
                        view.mixed_panes.activate(&identity);
                        view.mixed_tabs.select(&identity);
                        view.save_mixed_pane_layout(cx);
                        view.sync_web_preview_address(pane, &saved.id, cx);
                        view.native_web_preview
                            .borrow_mut()
                            .request_focus(pane, &saved.id);
                    }
                    Err(error) => view.model.set_error_status(tr(
                        view.settings_menu_locale,
                        if error.kind() == std::io::ErrorKind::Unsupported {
                            "This Alera Host version does not support web previews"
                        } else {
                            "Could not save web preview tab in Alera Host"
                        },
                    )),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn remove_web_preview_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Alera Host connection is unavailable",
            ));
            return;
        };
        let id = id.to_owned();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.host_workspace_tab_remove(&id) })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        view.web_preview_records.retain(|record| record.id != id);
                        view.sync_mixed_tabs(cx);
                        view.save_mixed_pane_layout(cx);
                    }
                    Err(error) => view.model.set_error_status(tr(
                        view.settings_menu_locale,
                        if error.kind() == std::io::ErrorKind::Unsupported {
                            "This Alera Host version does not support web previews"
                        } else {
                            "Could not remove web preview tab from Alera Host"
                        },
                    )),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
