//! Recreates the system webview in a child window and redocks its saved tab.
use super::*;
use crate::detached_web_preview_tab::DetachedWebPreviewPlacement;
use crate::native_web_preview_ui::{SharedNativeWebPreview, Target};
use crate::web_preview_tabs::retarget;
use alera_core::web_preview::WebPreviewTarget;
use std::{cell::RefCell, rc::Rc};

pub(super) struct DetachedWebPreviewWindow {
    pub placement: DetachedWebPreviewPlacement,
    pub target: Target,
    pub main: gpui::AnyWindowHandle,
    pub child: Option<gpui::AnyWindowHandle>,
}

struct DetachedWebPreviewView {
    owner: gpui::WeakEntity<Workbench>,
    ticket: u64,
    target: Target,
    surface: SharedNativeWebPreview,
    address: Entity<QuickOpenInput>,
    last_location: Option<String>,
    current_page: Rc<RefCell<Option<WebPreviewTarget>>>,
    locale: UiLocale,
}

impl Workbench {
    pub(super) fn can_detach_web_preview_tab(&self, identity: &WorkbenchTabIdentity) -> bool {
        if !cfg!(any(target_os = "windows", target_os = "macos"))
            || self.detached_editor_window.is_some()
            || self.detached_host_window.is_some()
            || self.detached_web_preview_window.is_some()
            || self.mixed_layout_restore.is_some()
            || self.worktree_busy
            || self.git_action_busy
            || self.explorer_drop_busy
        {
            return false;
        }
        let WorkbenchTabIdentity::WebPreview(id) = identity else {
            return false;
        };
        self.web_preview_native_target(id).is_some()
            && self.session_store.is_some()
            && self.mixed_tabs.contains(identity)
            && (self
                .mixed_panes
                .tabs_in(PaneSlot::Primary)
                .contains(identity)
                || self
                    .mixed_panes
                    .tabs_in(PaneSlot::Secondary)
                    .contains(identity))
    }

    pub(super) fn request_detach_web_preview_tab(
        &mut self,
        identity: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_detach_web_preview_tab(identity) {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Web preview cannot move to a new window right now",
            ));
            cx.notify();
            return;
        }
        let WorkbenchTabIdentity::WebPreview(id) = identity else {
            return;
        };
        let Some(mut target) = self.web_preview_native_target(id) else {
            return;
        };
        self.detached_web_preview_ticket = self.detached_web_preview_ticket.wrapping_add(1);
        let ticket = self.detached_web_preview_ticket;
        let Some(placement) = DetachedWebPreviewPlacement::capture(
            ticket,
            self.workspace_generation,
            id,
            &self.mixed_tabs,
            &self.mixed_panes,
        ) else {
            return;
        };
        if placement.was_active {
            if let Some(page) = self
                .native_web_preview
                .borrow()
                .current_address(placement.origin)
                .and_then(|address| web_preview_tabs::parse_address(&address))
            {
                target.page = page.clone();
                self.web_preview_detached_page = Some((id.clone(), page));
            }
        }
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let main = window.window_handle();
        let was_active = placement.was_active;
        self.detached_web_preview_window = Some(DetachedWebPreviewWindow {
            placement: placement.clone(),
            target: target.clone(),
            main,
            child: None,
        });
        self.sync_mixed_tabs(cx);
        self.native_web_preview
            .borrow_mut()
            .prepare(None, None, true);
        if was_active {
            if let Some(next) = self.mixed_panes.active_in(placement.origin).cloned() {
                self.focus_mixed_tab(&next, window, cx);
            }
        }
        self.save_mixed_pane_layout(cx);

        let close_owner = owner.clone();
        window.on_window_should_close(cx, move |_, cx| {
            close_owner
                .update(cx, |view, cx| {
                    if view.detached_web_preview_window.is_some() {
                        view.model.set_info_status(tr(
                            view.settings_menu_locale,
                            "Return the detached web preview before closing the main window",
                        ));
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
        });

        let profile_dir = self
            .session_store
            .as_ref()
            .map(|store| store.state_dir().join("web-preview"));
        cx.defer(move |cx| {
            let Some(parent) = owner.upgrade() else {
                return;
            };
            if !parent
                .read(cx)
                .detached_web_preview_window
                .as_ref()
                .is_some_and(|entry| entry.placement == placement && entry.child.is_none())
            {
                return;
            }
            let bounds = Bounds::centered(None, size(px(900.0), px(650.0)), cx);
            let child_owner = owner.clone();
            let child_target = target.clone();
            let child_profile_dir = profile_dir.clone();
            let result = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    window.set_window_title(&tr(locale, "Detached Web Preview"));
                    let child = cx.new(|cx| {
                        DetachedWebPreviewView::new(
                            child_owner.clone(),
                            ticket,
                            child_target,
                            child_profile_dir,
                            locale,
                            window,
                            cx,
                        )
                    });
                    let weak_child = child.downgrade();
                    let close_owner = child_owner.clone();
                    window.on_window_should_close(cx, move |_, cx| {
                        let current = weak_child
                            .update(cx, |view, _| view.current_page_target())
                            .ok()
                            .flatten();
                        let ready = weak_child
                            .update(cx, |view, _| view.release_native_surface())
                            .is_ok();
                        if !ready {
                            return true;
                        }
                        close_owner
                            .update(cx, |view, cx| {
                                view.return_detached_web_preview(ticket, current, cx)
                                    .is_some()
                            })
                            .unwrap_or(true)
                    });
                    child
                },
            );
            let _ = owner.update(cx, |view, cx| match result {
                Ok((child, _)) => {
                    if let Some(entry) = view
                        .detached_web_preview_window
                        .as_mut()
                        .filter(|entry| entry.placement.ticket == ticket)
                    {
                        entry.child = Some(child);
                        view.model
                            .set_info_status(tr(locale, "Web preview moved to a new window"));
                    } else {
                        cx.defer(move |cx| {
                            let _ = child.update(cx, |_, window, _| window.remove_window());
                        });
                    }
                }
                Err(_) => {
                    view.return_detached_web_preview(ticket, None, cx);
                    view.model.set_error_status(tr(
                        locale,
                        "Could not open detached window; original tab kept",
                    ));
                }
            });
        });
        cx.notify();
    }

    pub(super) fn retarget_detached_web_preview(
        &mut self,
        ticket: u64,
        target: WebPreviewTarget,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(entry) = self
            .detached_web_preview_window
            .as_mut()
            .filter(|entry| entry.placement.ticket == ticket)
        else {
            return false;
        };
        entry.target.page = target.clone();
        let id = entry.placement.id.clone();
        self.persist_detached_web_preview_target(&id, &target, cx);
        true
    }

    fn persist_detached_web_preview_target(
        &mut self,
        id: &str,
        target: &WebPreviewTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Alera Host connection is unavailable",
            ));
            cx.notify();
            return;
        };
        let Some(record) = self.web_preview_record(id).cloned() else {
            self.model.set_error_status(tr(
                self.settings_menu_locale,
                "Could not save web preview tab in Alera Host",
            ));
            cx.notify();
            return;
        };
        let next = retarget(&record, target, chrono::Utc::now());
        if let Some(record) = self
            .web_preview_records
            .iter_mut()
            .find(|record| record.id == id)
        {
            *record = next.clone();
        }
        self.web_preview_mutation_request = self.web_preview_mutation_request.wrapping_add(1);
        let request = self.web_preview_mutation_request;
        let generation = self.workspace_generation;
        let id = id.to_owned();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.host_workspace_tab_upsert(&next) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.web_preview_mutation_request != request
                {
                    return;
                }
                match result {
                    Ok(saved) => {
                        if let Some(record) = view
                            .web_preview_records
                            .iter_mut()
                            .find(|record| record.id == id)
                        {
                            *record = saved;
                        }
                        view.sync_mixed_tabs(cx);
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

    fn return_detached_web_preview(
        &mut self,
        ticket: u64,
        current: Option<WebPreviewTarget>,
        cx: &mut Context<Self>,
    ) -> Option<(
        gpui::AnyWindowHandle,
        Option<gpui::AnyWindowHandle>,
        WorkbenchTabIdentity,
    )> {
        let entry = self
            .detached_web_preview_window
            .as_ref()
            .filter(|entry| entry.placement.ticket == ticket)?;
        let placement = entry.placement.clone();
        let main = entry.main;
        let child = entry.child;
        self.web_preview_detached_page = Some((
            placement.id.clone(),
            current.unwrap_or_else(|| entry.target.page.clone()),
        ));
        self.detached_web_preview_window = None;
        self.sync_mixed_tabs(cx);
        placement.restore(
            self.workspace_generation,
            &mut self.mixed_tabs,
            &mut self.mixed_panes,
        );
        self.save_mixed_pane_layout(cx);
        self.model.set_info_status(tr(
            self.settings_menu_locale,
            "Web preview returned to main window",
        ));
        cx.notify();
        Some((main, child, placement.identity()))
    }
}

impl DetachedWebPreviewView {
    fn new(
        owner: gpui::WeakEntity<Workbench>,
        ticket: u64,
        target: Target,
        profile_dir: Option<PathBuf>,
        locale: UiLocale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = Rc::new(RefCell::new(native_web_preview_ui::NativeWebPreview::new(
            profile_dir,
        )));
        let page_loads = surface.borrow().subscribe_page_loads();
        cx.spawn(async move |view, cx| {
            while let Ok(id) = page_loads.recv().await {
                if view
                    .update(cx, |view, cx| {
                        if view.target.id != id {
                            return;
                        }
                        let location = view.surface.borrow().current_address(PaneSlot::Primary);
                        let last = view.last_location.clone();
                        if view.address.read(cx).query() == last.as_deref().unwrap_or("")
                            && location
                                .as_deref()
                                .is_some_and(|location| location != last.as_deref().unwrap_or(""))
                        {
                            if let Some(location) = location {
                                view.address
                                    .update(cx, |input, cx| input.set_query(&location, cx));
                                view.last_location = Some(location);
                            }
                        }
                        *view.current_page.borrow_mut() = view.current_page_target();
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let address =
            cx.new(|cx| QuickOpenInput::with_placeholder("Web address or workspace HTML file", cx));
        cx.observe(&address, |_, _, cx| cx.notify()).detach();
        if let Some(parent) = owner.upgrade() {
            cx.observe(&parent, |_, _, cx| cx.notify()).detach();
            let child = window.window_handle();
            cx.observe_release(&parent, move |_, _, cx| {
                cx.defer(move |cx| {
                    let _ = child.update(cx, |_, window, _| window.remove_window());
                });
            })
            .detach();
        }
        let current_page = Rc::new(RefCell::new(None));
        let release_owner = owner.clone();
        let released_page = current_page.clone();
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                let page = released_page.borrow().clone();
                let _ = release_owner.update(cx, |view, cx| {
                    view.return_detached_web_preview(ticket, page, cx);
                });
            });
        })
        .detach();
        window.defer(cx, {
            let address = address.clone();
            move |window, cx| window.focus(&address.read(cx).focus_handle(cx), cx)
        });
        Self {
            owner,
            ticket,
            target,
            surface,
            address,
            last_location: None,
            current_page,
            locale,
        }
    }

    fn current_page_target(&self) -> Option<WebPreviewTarget> {
        let current = self.surface.borrow().current_address(PaneSlot::Primary)?;
        WebPreviewTarget::from_payload(&serde_json::json!({
            "source": if current.starts_with("http://") || current.starts_with("https://") { "url" } else { "file" },
            "value": current,
        }))
    }

    fn release_native_surface(&mut self) {
        self.surface.borrow_mut().prepare(None, None, true);
    }

    fn submit_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.address.read(cx).query().trim().to_owned();
        let Some(target) = web_preview_tabs::parse_address(&value) else {
            if let Some(owner) = self.owner.upgrade() {
                owner
                    .update(cx, |view, cx| {
                        view.model.set_error_status(tr(
                            view.settings_menu_locale,
                            "Enter a workspace HTML file or a valid HTTP or HTTPS address",
                        ));
                        cx.notify();
                    });
            }
            return;
        };
        let changed = self
            .owner
            .update(cx, |view, cx| {
                view.retarget_detached_web_preview(self.ticket, target.clone(), cx)
            })
            .unwrap_or(false);
        if changed {
            self.target.page = target;
            self.last_location = Some(value);
            self.surface
                .borrow_mut()
                .prepare(Some(self.target.clone()), None, false);
            window.refresh();
        }
    }

    fn return_to_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current_page_target();
        self.release_native_surface();
        let result = self
            .owner
            .update(cx, |view, cx| {
                view.return_detached_web_preview(self.ticket, current, cx)
            })
            .ok()
            .flatten();
        if let Some((main, _, identity)) = result {
            let owner = self.owner.clone();
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| {
                    window.activate_window();
                    let _ =
                        owner.update(cx, |view, cx| view.focus_mixed_tab(&identity, window, cx));
                });
            });
            window.remove_window();
        }
    }
}

impl Render for DetachedWebPreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view_id = cx.entity_id();
        if let Some(owner) = self.owner.upgrade() {
            self.locale = owner.read(cx).settings_menu_locale;
        }
        self.surface
            .borrow_mut()
            .prepare(Some(self.target.clone()), None, false);
        let location = self
            .surface
            .borrow()
            .current_address(PaneSlot::Primary)
            .unwrap_or_else(|| match &self.target.page {
                WebPreviewTarget::File(path) | WebPreviewTarget::Url(path) => path.clone(),
            });
        if self.address.read(cx).query() == self.last_location.as_deref().unwrap_or("")
            && location != self.last_location.as_deref().unwrap_or("")
        {
            self.address
                .update(cx, |input, cx| input.set_query(&location, cx));
            self.last_location = Some(location);
        }
        *self.current_page.borrow_mut() = self.current_page_target();
        let surface = self.surface.clone();
        let target = self.target.clone();
        let default_url = surface
            .borrow()
            .current_default_browser_url(PaneSlot::Primary)
            .or_else(|| match &target.page {
                WebPreviewTarget::Url(url) => Some(url.clone()),
                WebPreviewTarget::File(path) => {
                    web_preview_tabs::file_default_browser_url(&target.root, path)
                }
            });
        let default_surface = surface.clone();
        let default_target = target.clone();
        let address = self.address.clone();
        let pane_target = self.target.clone();
        let ticket = self.ticket;
        let locale = self.locale;
        let status = self
            .surface
            .borrow()
            .error(PaneSlot::Primary)
            .map(|error| alera_gpui_desktop::native_i18n::tr_message(locale, error));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        native_components::compact_action(
                            "detached-preview-back",
                            tr(locale, "Back"),
                            true,
                        )
                        .on_click({
                            let surface = surface.clone();
                            move |_, _, _| surface.borrow().go_back(PaneSlot::Primary)
                        }),
                    )
                    .child(
                        native_components::compact_action(
                            "detached-preview-forward",
                            tr(locale, "Forward"),
                            true,
                        )
                        .on_click({
                            let surface = surface.clone();
                            move |_, _, _| surface.borrow().go_forward(PaneSlot::Primary)
                        }),
                    )
                    .child(
                        native_components::compact_action(
                            "detached-preview-reload",
                            tr(locale, "Reload"),
                            true,
                        )
                        .on_click({
                            let surface = surface.clone();
                            move |_, _, cx| {
                                surface.borrow_mut().retry(PaneSlot::Primary);
                                cx.notify(view_id);
                            }
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_key_down(cx.listener(
                                |this, event: &gpui::KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "return") {
                                        this.submit_address(window, cx);
                                    }
                                },
                            ))
                            .child(address),
                    )
                    .child(
                        native_components::compact_action(
                            "detached-preview-go",
                            tr(locale, "Go"),
                            true,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.submit_address(window, cx)),
                        ),
                    )
                    .child(
                        native_components::compact_action(
                            "detached-preview-default-browser",
                            tr(locale, "Open in Default Browser"),
                            default_url.is_some(),
                        )
                        .on_click(move |_, _, cx| {
                            let current = default_surface
                                .borrow()
                                .current_default_browser_url(PaneSlot::Primary)
                                .or_else(|| match &default_target.page {
                                    WebPreviewTarget::Url(url) => Some(url.clone()),
                                    WebPreviewTarget::File(path) => {
                                        web_preview_tabs::file_default_browser_url(
                                            &default_target.root,
                                            path,
                                        )
                                    }
                                });
                            if let Some(url) = current {
                                cx.open_url(&url);
                            }
                        }),
                    )
                    .child(
                        native_components::compact_action(
                            "detached-preview-return",
                            tr(locale, "Move to Main Window"),
                            true,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.return_to_main(window, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .id("detached-web-preview-canvas")
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .when_some(status, |body, status| {
                        body.child(
                            div()
                                .absolute()
                                .top_3()
                                .left_3()
                                .right_3()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(PANEL))
                                .text_sm()
                                .text_color(rgb(TEXT))
                                .child(status),
                        )
                    })
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                surface.borrow_mut().place(
                                    PaneSlot::Primary,
                                    &pane_target,
                                    bounds,
                                    window,
                                )
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    ),
            )
    }
}
