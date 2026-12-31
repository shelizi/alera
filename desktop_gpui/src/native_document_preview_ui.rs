//! Windows document preview tabs. Reuse the read-only Explorer strip so a
//! document never acquires an editable text buffer or loses another tab's undo.
use super::*;
use alera_native_preview::{PreviewAnchor, PreviewRequest, PreviewWorker, Unavailable, WorkerStatus};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, rc::Rc};
use windows::Win32::Foundation::{HWND, RECT};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Target {
    root: PathBuf,
    path: PathBuf,
    route: alera_gpui_desktop::model::NativePreviewRoute,
}

struct Live {
    target: Target,
    worker: PreviewWorker,
    anchor: PreviewAnchor,
}

#[derive(Default)]
pub(super) struct Surface {
    desired: Option<Target>,
    live: Option<Live>,
    blocked: bool,
    /// A pending frame callback only polls this surface, never an old workspace.
    monitor_running: bool,
    find: Option<DocumentFind>,
    full_width: bool,
}
pub(super) type SharedSurface = Rc<RefCell<Surface>>;

/// Responsive reading width in logical pixels, shared with Classic's policy.
/// Unknown native handlers retain their original full viewport.
fn centered_document_width(path: &Path) -> Option<f32> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "xls" | "xlsx" | "xlsm" => Some(1280.0),
        "doc" | "docx" | "docm" | "ppt" | "pptx" | "pptm" => Some(960.0),
        _ => None,
    }
}

/// Pictures Classic shows inline. GPUI draws them itself, so they need neither
/// a preview handler nor a native window.
fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"]
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

/// Windows keeps the Mark of the Web in an alternate data stream.
fn has_web_mark(path: &Path) -> bool {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::metadata(PathBuf::from(stream)).is_ok()
}

fn refusal_reason(path: &Path, reason: Unavailable) -> &'static str {
    if reason == Unavailable::UntrustedSource && has_web_mark(path) {
        "This file was downloaded from the Internet, so Alera does not preview it."
    } else {
        reason.message()
    }
}

/// Center within the actual editor pane before clipping to its visible
/// bounds; use all available width on small panes, including split editors.
fn centered_horizontal_bounds(left: f32, right: f32, cap: Option<f32>) -> (f32, f32) {
    let available = (right - left).max(0.0);
    let width = cap.map_or(available, |cap| available.min(cap));
    let gutter = (available - width) * 0.5;
    (left + gutter, right - gutter)
}

enum Place {
    Pending,
    Ready,
    Hidden,
    Failed(Unavailable),
}
impl Surface {
    fn prepare(&mut self, desired: Option<Target>, blocked: bool) {
        if self.find.as_ref().is_some_and(|find| Some(&find.target) != desired.as_ref()) {
            self.find = None;
        }
        if self.desired != desired { self.full_width = false; }
        self.desired = desired;
        self.blocked = blocked;
        if let Some(live) = &mut self.live {
            if self.desired.as_ref() != Some(&live.target) {
                live.anchor.hide();
                live.worker.close();
            } else if blocked {
                live.anchor.hide();
            }
            if matches!(live.worker.status(), WorkerStatus::Closed | WorkerStatus::Unavailable(_))
                && self.desired.as_ref() != Some(&live.target) {
                self.live = None;
            }
        }
    }
    fn place(&mut self, target: &Target, hwnd: HWND, rect: RECT, blocked: bool) -> Place {
        if self.desired.as_ref() != Some(target) { return Place::Hidden; }
        self.blocked = blocked;
        if let Some(live) = &mut self.live {
            if &live.target != target {
                live.anchor.hide();
                live.worker.close();
                if !matches!(live.worker.status(), WorkerStatus::Closed | WorkerStatus::Unavailable(_)) {
                    return Place::Pending;
                }
                self.live = None;
            } else if live.worker.status() == WorkerStatus::Closed {
                // A -> B -> A while A is shutting down must restart A,
                // not treat our own cancellation as an Office failure.
                self.live = None;
            }
        }
        if blocked {
            if let Some(live) = &mut self.live { live.anchor.hide(); }
            return Place::Hidden;
        }
        if let Some(live) = &mut self.live {
            if let WorkerStatus::Unavailable(reason) = live.worker.status() {
                live.anchor.hide();
                self.live = None;
                return Place::Failed(reason);
            }
        }
        if self.live.is_none() {
            let Ok(executable) = std::env::current_exe() else {
                return Place::Failed(Unavailable::ActivationFailed);
            };
            let mut anchor = match unsafe { PreviewAnchor::new(hwnd) } {
                Ok(anchor) => anchor,
                Err(reason) => return Place::Failed(reason),
            };
            // A minimized or zero-sized pane is not an unsupported document.
            let Ok(size) = anchor.position(rect) else { return Place::Hidden; };
            let worker = match PreviewWorker::start(PreviewRequest {
                executable, root: target.root.clone(), path: target.path.clone(),
                anchor: anchor.handle(), size,
            }) {
                Ok(worker) => worker,
                Err(reason) => return Place::Failed(reason),
            };
            self.live = Some(Live { target: target.clone(), worker, anchor });
        }
        let live = self.live.as_mut().unwrap();
        let Ok(size) = live.anchor.position(rect) else {
            live.anchor.hide();
            return Place::Hidden;
        };
        let _ = live.worker.resize(size);
        match live.worker.status() {
            WorkerStatus::Ready if live.worker.applied_size() == Some(size) => {
                live.anchor.show();
                Place::Ready
            }
            // Preserve an already visible child during a valid clipped resize.
            // A hidden anchor is only shown after the worker acknowledges size.
            WorkerStatus::Ready => Place::Pending,
            WorkerStatus::Loading | WorkerStatus::Closing => Place::Pending,
            WorkerStatus::Closed => Place::Failed(Unavailable::WorkerExited),
            WorkerStatus::Unavailable(reason) => {
                live.anchor.hide();
                Place::Failed(reason)
            }
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        if let Some(live) = &mut self.live { live.anchor.hide(); live.worker.close(); }
    }
}

impl Workbench {
    fn native_document_target(&self) -> Option<Target> {
        let route = self.model.native_preview_route(self.workspace_generation, PaneSlot::Primary)?;
        let tab = self.model.native_preview_for_route(self.workspace_generation, route)?;
        Some(Target {
            root: alera_gpui_desktop::dropped_files::document_root(self.model.root(), &tab.path),
            path: tab.path.clone(),
            route,
        })
    }

    fn visible_native_document_target(&self) -> Option<Target> {
        (!self.git_original_active && (self.explorer_preview_active || self.mixed_tabs.entries().is_empty()))
            .then(|| self.native_document_target())
            .flatten()
    }

    /// Both the renderer owning this route and its visible selection must
    /// still match when deferred native worker/toolbar actions arrive.
    fn native_document_action_is_current(&self, target: &Target) -> bool {
        self.visible_native_document_target().as_ref() == Some(target)
            && self.native_document_preview.borrow().desired.as_ref() == Some(target)
    }

    pub(super) fn try_open_native_document_preview(
        &mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool {
        // Association resolution is only a probe; COM activation always runs
        // in a separate worker process. Missing handler takes the old dialog.
        let root = alera_gpui_desktop::dropped_files::document_root(self.model.root(), path);
        let probed = if is_picture(path) { Ok(()) } else { alera_native_preview::probe(&root, path) };
        if let Err(reason) = probed {
            // Known document containers were rejected as text by design.
            // Show the real native-preview reason, not a text editor error.
            // Keep the old text-size message for genuinely oversized text.
            if alera_gpui_desktop::model::external_document_format(path) {
                self.offer_default_application(path.to_path_buf(), refusal_reason(path, reason).into(), window, cx);
                cx.notify();
                return true;
            }
            return false;
        }
        if !self.model.open_native_document(path) { return false; }
        self.release_primary_center_overlays(PaneSlot::Primary);
        self.mixed_panes.focus_pane(PaneSlot::Primary);
        self.explorer_preview_active = true;
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.uncover_workspace();
        self.global_agent_history_open = false;
        self.center_view = CenterView::Editor;
        window.focus(&self.explorer_keyboard_focus, cx);
        if self.mixed_panes.has_secondary() && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty() {
            self.persist_preview_selection_change(false, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn open_native_document_preview_from_git_diff(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.model.external_open_reason(path).is_none() || !self.model.open_native_document(path) {
            return false;
        }
        self.release_primary_center_overlays(PaneSlot::Primary);
        self.mixed_panes.focus_pane(PaneSlot::Primary);
        self.explorer_preview_active = true;
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.uncover_workspace();
        self.global_agent_history_open = false;
        self.center_view = CenterView::Editor;
        self.model
            .set_status("Binary diff unavailable; showing document preview");
        if self.mixed_panes.has_secondary()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
        {
            self.persist_preview_selection_change(false, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn prepare_native_document_preview(
        &self, visible: bool, window: &mut Window, cx: &mut Context<Self>,
    ) {
        let target = visible.then(|| self.native_document_target()).flatten()
            .filter(|target| !is_picture(&target.path));
        // The same overlays that cover a web preview cover a document.
        let blocked = self.native_web_preview_overlay_is_open(window, cx);
        self.native_document_preview.borrow_mut().prepare(target, blocked);
    }

    fn fallback_native_document(&mut self, target: &Target, reason: Unavailable, window: &mut Window, cx: &mut Context<Self>) {
        if !self.native_document_action_is_current(target)
            || !self.model.close_native_preview_route(self.workspace_generation, target.route)
        {
            return;
        }
        self.explorer_preview_active = !self.model.tabs().is_empty();
        self.native_document_preview.borrow_mut().prepare(None, true);
        self.persist_preview_selection_change(true, cx);
        // Preserve the established explicit platform-open confirmation and
        // workspace generation check rather than automatically launching Office.
        self.offer_default_application(target.path.clone(), reason.message().into(), window, cx);
        cx.notify();
    }

    fn cancel_native_document(&mut self, target: &Target, cx: &mut Context<Self>) {
        // Closing the tab immediately hides its anchor and requests worker
        // cancellation; never launch Office or close any other document.
        if !self.native_document_action_is_current(target)
            || !self.model.close_native_preview_route(self.workspace_generation, target.route)
        {
            return;
        }
        self.explorer_preview_active = !self.model.tabs().is_empty();
        self.native_document_preview.borrow_mut().prepare(None, true);
        self.persist_preview_selection_change(true, cx);
        cx.notify();
    }

    pub(super) fn render_native_document_preview(
        &mut self, window: &mut Window, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let Some(target) = self.native_document_target() else {
            return div().into_any_element();
        };
        if is_picture(&target.path) {
            let failed = tr(locale, "The picture could not be shown.");
            return div()
                .id("native-picture-preview-pane")
                .flex_1().min_h_0().min_w_0().overflow_hidden().p_2()
                .bg(rgb(BG))
                .child(gpui::img(target.path.clone())
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain)
                    .with_fallback(move || {
                        div().size_full().flex().items_center().justify_center()
                            .text_sm().text_color(rgb(MUTED)).child(failed.clone())
                            .into_any_element()
                    }))
                .into_any_element();
        }
        let surface = self.native_document_preview.clone();
        let owner = cx.entity().downgrade();
        let live_ready = surface.borrow().live.as_ref().is_some_and(|live|
            live.target == target && live.worker.status() == WorkerStatus::Ready);
        let blocked = self.native_web_preview_overlay_is_open(window, cx);
        let message = if blocked { "Document preview paused while an overlay is active" }
            else if live_ready { "Native document preview" }
            else { "Loading native document preview…" };
        let cancel_target = target.clone();
        let width_target = target.clone();
        let find_panel = self.render_document_find(&target, cx);
        let width = centered_document_width(&target.path);
        let full_width = surface.borrow().full_width;
        // Reserve a separate toolbar while loading, outside the native HWND.
        // The user can cancel even when the preview handler is blocked in COM.
        div()
            .id("native-document-preview-pane")
            .flex_1().min_h_0().min_w_0().flex().flex_col().overflow_hidden()
            .bg(rgb(BG))
            .when(!live_ready && !blocked, |pane| pane.child(
                div().flex().items_center().justify_between().gap_2().px_3().py_2()
                    .child(div().text_xs().text_color(rgb(MUTED))
                        .child(tr(locale, "Large or complex documents may take longer.")))
                    .child(native_components::compact_action("cancel-native-document-preview", tr(locale, "Cancel"), true)
                        .on_click(cx.listener(move |view, _, _, cx| view.cancel_native_document(&cancel_target, cx))))
            ))
            .when_some(width, |pane, _| pane.child(
                div().flex().justify_end().px_3().py_1().child(
                    native_components::compact_action("native-document-preview-width",
                        if full_width { tr(locale, "Center preview") } else { tr(locale, "Fit preview to width") }, true)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if !view.native_document_action_is_current(&width_target) { return; }
                            let mut surface = view.native_document_preview.borrow_mut();
                            surface.full_width = !surface.full_width;
                            drop(surface);
                            cx.notify();
                        }))
                )
            ))
            .child(find_panel)
            .child(div().flex_1().min_h_0().min_w_0().relative().overflow_hidden()
            .child(div().size_full().flex().items_center().justify_center()
                .text_sm().text_color(rgb(MUTED)).child(tr_message(locale, &message)))
            .child(gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let Ok(handle) = HasWindowHandle::window_handle(window) else { return; };
                    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return; };
                    let hwnd = HWND(handle.hwnd.get() as *mut _);
                    // SAFETY: the live window being painted on its UI thread.
                    unsafe { alera_native_preview::clip_native_children(handle.hwnd.get() as usize) };
                    let scale = window.scale_factor();
                    let clip = window.content_mask().bounds;
                    let (left, right) = centered_horizontal_bounds(
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.x + bounds.size.width),
                        if full_width { None } else { width },
                    );
                    let left = left.max(f32::from(clip.origin.x));
                    let top = f32::from(bounds.origin.y.max(clip.origin.y));
                    let right = right.min(f32::from(clip.origin.x + clip.size.width));
                    let bottom = f32::from((bounds.origin.y + bounds.size.height).min(clip.origin.y + clip.size.height));
                    let rect = RECT {
                        left: (left * scale).ceil() as i32,
                        top: (top * scale).ceil() as i32,
                        right: (right * scale).floor() as i32,
                        bottom: (bottom * scale).floor() as i32,
                    };
                    let blocked = blocked || window.has_active_dialog(cx) || window.has_active_sheet(cx);
                    let outcome = surface.borrow_mut().place(&target, hwnd, rect, blocked);
                    if let Place::Failed(reason) = outcome {
                        let owner = owner.clone();
                        let target = target.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = owner.update(cx, |view, cx| view.fallback_native_document(&target, reason, window, cx));
                        });
                    }
                    // Root layers may change without re-rendering the Workbench.
                    // Poll only this one active/retiring surface, without asking
                    // GPUI to paint continuously while the document is idle.
                    if !surface.borrow().monitor_running {
                        surface.borrow_mut().monitor_running = true;
                        monitor(surface.clone(), owner.clone(), window, cx);
                    }
                },
            ).absolute().inset_0().size_full()))
            .into_any_element()
    }
}

/// Poll at a bounded cadence; never run a continuous GPUI render loop for
/// a static Office document. Repaint only when worker/overlay state changes.
fn monitor(surface: SharedSurface, owner: gpui::WeakEntity<Workbench>, window: &Window, cx: &App) {
    let executor = cx.background_executor().clone();
    window.spawn(cx, async move |cx| {
        let mut previous_status = None;
        let mut previous_size = None;
        loop {
            executor.timer(Duration::from_millis(50)).await;
            let step = cx.update(|window, cx| {
                let Some(entity) = owner.upgrade() else { return false; };
                let (blocked, selected) = entity.update(cx, |view, cx| {
                    (view.native_web_preview_overlay_is_open(window, cx),
                        view.visible_native_document_target())
                });
                let (desired, changed, status, applied, failed, running, search_changed) = {
                    let mut s = surface.borrow_mut();
                    if s.desired.is_some() && s.desired != selected {
                        s.prepare(None, true);
                    }
                    let desired = s.desired.clone();
                    let changed = s.blocked != blocked;
                    s.blocked = blocked;
                    if blocked {
                        if let Some(live) = &mut s.live { live.anchor.hide(); }
                    }
                    let status = s.live.as_ref().map(|live| live.worker.status());
                    let applied = s.live.as_ref().and_then(|live| live.worker.applied_size());
                    let failed = s.live.as_ref().and_then(|live| {
                        if desired.as_ref() != Some(&live.target) { return None; }
                        match live.worker.status() {
                            WorkerStatus::Unavailable(reason) => Some(reason),
                            _ => None,
                        }
                    });
                    if desired.is_none()
                        && matches!(status, Some(WorkerStatus::Closed | WorkerStatus::Unavailable(_))) {
                        s.live = None;
                    }
                    let anchor = s.live.as_ref().filter(|live|
                        desired.as_ref() == Some(&live.target)
                        && live.anchor.is_visible() && live.worker.status() == WorkerStatus::Ready
                        && live.anchor.has_applied_size(live.worker.applied_size())
                    ).map(|live| live.anchor.handle());
                    let search_changed = s.find.as_mut().is_some_and(|find| {
                        let changed = find.poll();
                        if blocked {
                            let previous = find.navigation.status();
                            if previous == NavigationStatus::Pending {
                                find.waiting_for_preview = true;
                            }
                            find.navigation.cancel();
                            return changed || previous != NavigationStatus::Idle;
                        }
                        let started = anchor.is_some() && find.start_location();
                        if let Ok(exe) = std::env::current_exe() {
                            return find.navigation.tick(&exe, anchor) || changed || started;
                        }
                        changed || started
                    });
                    (desired, changed, status, applied, failed, s.desired.is_some() || s.live.is_some(), search_changed)
                };
                if !blocked {
                    if let (Some(target), Some(reason)) = (&desired, failed) {
                        let _ = owner.update(cx, |view, cx| view.fallback_native_document(target, reason, window, cx));
                        return false;
                    }
                }
                if running && (changed || search_changed || status != previous_status || applied != previous_size) {
                    cx.notify(entity.entity_id());
                }
                previous_status = status;
                previous_size = applied;
                running
            }).unwrap_or(false);
            if !step { break; }
        }
        surface.borrow_mut().monitor_running = false;
    }).detach();
}

// The probe exists only in debug smoke builds and is activated by the synthetic
// XLSX fixture. Ordinary app sessions always write to the real clipboard.
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[derive(Default)]
struct CellClipboardProbe {
    bounds: std::collections::HashMap<&'static str, gpui::Bounds<gpui::Pixels>>,
    writes: Vec<String>,
}
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
thread_local! {
    static CELL_CLIPBOARD_PROBE: RefCell<Option<CellClipboardProbe>> = const { RefCell::new(None) };
}
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
fn cell_clipboard_probe_active() -> bool {
    CELL_CLIPBOARD_PROBE.with(|probe| probe.borrow().is_some())
}
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
fn cell_clipboard_probe_canvas(id: &'static str) -> gpui::AnyElement {
    gpui::canvas(|bounds, _, _| bounds, move |bounds, _, _, _| {
        CELL_CLIPBOARD_PROBE.with(|probe| {
            if let Some(probe) = probe.borrow_mut().as_mut() {
                probe.bounds.insert(id, bounds);
            }
        });
    }).absolute().inset_0().size_full().into_any_element()
}
fn cell_reference_button(
    _probe_id: &'static str,
    button: gpui_kit::component::button::Button,
) -> gpui::AnyElement {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    if cell_clipboard_probe_active() {
        return div().relative().flex_shrink_0().child(button)
            .child(cell_clipboard_probe_canvas(_probe_id)).into_any_element();
    }
    button.into_any_element()
}
fn write_cell_reference(reference: String, cx: &mut App) {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    if cell_clipboard_probe_active() {
        CELL_CLIPBOARD_PROBE.with(|probe| {
            if let Some(probe) = probe.borrow_mut().as_mut() {
                probe.writes.push(reference);
            }
        });
        return;
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(reference));
}
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
fn cell_clipboard_probe_click(id: &'static str, window: &mut Window, cx: &mut App) -> bool {
    let bounds = CELL_CLIPBOARD_PROBE.with(|probe| {
        probe.borrow().as_ref().and_then(|probe| probe.bounds.get(id).copied())
    });
    let Some(bounds) = bounds else { return false; };
    if bounds.size.width < px(12.) || bounds.size.height < px(12.) { return false; }
    let position = gpui::point(bounds.left() + bounds.size.width / 2.,
        bounds.top() + bounds.size.height / 2.);
    let modifiers = gpui::Modifiers::default();
    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position, modifiers, pressed_button: None,
    }), cx);
    window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left, position, modifiers, click_count: 1, first_mouse: false,
    }), cx);
    window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left, position, modifiers, click_count: 1,
    }), cx);
    true
}
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
fn cell_clipboard_probe_writes(expected: &[&str]) -> bool {
    CELL_CLIPBOARD_PROBE.with(|probe| probe.borrow().as_ref().is_some_and(|probe|
        probe.writes.iter().map(String::as_str).eq(expected.iter().copied())))
}

/// Runs only under the existing isolated debug Workbench smoke harness.
/// All files are copied from the generated, non-sensitive QA fixture set.
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) struct PreviewSmoke {
    step: u8,
    since: Instant,
    old_anchor: Option<usize>,
    old_worker: Option<u32>,
    centered_rect: Option<RECT>,
    saw_highlight: bool,
    copy_stage: u8,
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
impl PreviewSmoke {
    pub(super) fn new() -> Self {
        Self { step: 0, since: Instant::now(), old_anchor: None, old_worker: None, centered_rect: None, saw_highlight: false, copy_stage: 0 }
    }

    pub(super) fn tick(
        &mut self,
        root: &Path,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindow, GetWindowLongW, GetWindowThreadProcessId, GetWindowRect, IsWindow, IsWindowVisible,
            GWL_STYLE, GW_CHILD, WS_VISIBLE,
        };
        let fail = |msg: &str| -> Result<bool, String> { Err(msg.into()) };
        if self.since.elapsed() > Duration::from_secs(28) {
            return Err(format!("native preview smoke timed out at step {}", self.step));
        }
        let live = {
            let view = entity.read(cx);
            let surface = view.native_document_preview.borrow();
            surface.live.as_ref().map(|live| {
                let anchor = HWND(live.anchor.handle() as *mut _);
                let mut pid = 0;
                let child = unsafe { GetWindow(anchor, GW_CHILD) }.ok();
                if let Some(child) = child {
                    unsafe { GetWindowThreadProcessId(child, Some(&mut pid)); }
                }
                let office_child = child.and_then(|child| unsafe { GetWindow(child, GW_CHILD) }.ok()).is_some();
                let visible = unsafe { GetWindowLongW(anchor, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0;
                (live.target.path.clone(), live.worker.status(), anchor.0 as usize, pid, office_child, visible)
            })
        };
        match self.step {
            0 => {
                // Geometry is independent of physical monitor size.
                assert_eq!(centered_horizontal_bounds(100.0, 1700.0, Some(960.0)), (420.0, 1380.0));
                assert_eq!(centered_horizontal_bounds(100.0, 800.0, Some(960.0)), (100.0, 800.0));
                assert_eq!(centered_horizontal_bounds(100.0, 1700.0, Some(1280.0)), (260.0, 1540.0));
                assert_eq!(centered_horizontal_bounds(100.0, 1700.0, None), (100.0, 1700.0));
                window.resize(size(px(1800.), px(950.)));
                let fixtures = std::env::var_os("ALERA_GPUI_NATIVE_PREVIEW_FIXTURES")
                    .ok_or("missing synthetic native-preview fixture directory")?;
                let fixtures = PathBuf::from(fixtures);
                for file in ["sample.docx", "sample.xlsx", "sample.alera-no-preview-20261206", "internet.docx"] {
                    std::fs::copy(fixtures.join(file), root.join(file)).map_err(|e| e.to_string())?;
                }
                std::fs::write(root.join("internet.docx:Zone.Identifier"), "[ZoneTransfer]\nZoneId=3\n")
                    .map_err(|e| e.to_string())?;
                // Make the unknown-format fixture binary so the existing
                // text editor rejects it, rather than stealing a valid text file.
                std::fs::write(root.join("sample.alera-no-preview-20261206"), [0, 255, 0, 254])
                    .map_err(|e| e.to_string())?;
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.docx"), true, window, cx));
            }
            1 | 4 | 6 => {
                let expected = if self.step == 4 { "sample.xlsx" } else { "sample.docx" };
                let Some((path, status, anchor, pid, office_child, visible)) = live else { return Ok(false); };
                if status != WorkerStatus::Ready || !visible || !office_child
                    || path.file_name().and_then(|s| s.to_str()) != Some(expected) {
                    return Ok(false);
                }
                if pid == 0 || pid == std::process::id() { return fail("Office worker is not isolated"); }
                if self.step == 1 {
                    self.old_anchor = Some(anchor);
                    self.old_worker = Some(pid);
                    println!("PREVIEW_PASS DOCX native child and separate PID");
                    window.open_alert_dialog(cx, |dialog, _, _| dialog.title("Native preview smoke"));
                } else if self.step == 4 {
                    if self.old_worker == Some(pid) { return fail("XLSX reused old worker"); }
                    if self.old_anchor.is_some_and(|old| old != anchor && unsafe { IsWindow(Some(HWND(old as *mut _))).as_bool() }) {
                        return fail("old DOCX anchor still exists");
                    }
                    println!("PREVIEW_PASS XLSX replaces DOCX without stale child");
                    entity.update(cx, |view, cx| {
                        view.click_explorer_file(&root.join("b-small.txt"), true, window, cx)
                    });
                } else {
                    println!("PREVIEW_PASS return to DOCX");
                    entity.update(cx, |view, cx| {
                        if let Some(index) = view.model.active_tab() {
                            view.close_legacy_preview_tab(index, cx);
                        }
                    });
                }
            }
            2 => {
                if !window.has_active_dialog(cx) || live.as_ref().is_none_or(|s| s.5) {
                    return Ok(false);
                }
                println!("PREVIEW_PASS modal hides native child");
                window.close_dialog(cx);
            }
            3 => {
                if window.has_active_dialog(cx) || live.as_ref().is_none_or(|s| !s.5 || s.3 == 0) {
                    return Ok(false);
                }
                if live.as_ref().map(|s| s.3) != self.old_worker { return fail("modal restarted Office worker"); }
                println!("PREVIEW_PASS modal dismissal resumes same worker");
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.xlsx"), true, window, cx));
            }
            5 => {
                if live.is_some() { return Ok(false); }
                let view = entity.read(cx);
                if view.explorer_preview_active || view.focused_editor().is_none() {
                    return Ok(false);
                }
                println!("PREVIEW_PASS normal text editor replaces native preview");
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.docx"), true, window, cx));
            }
            7 => {
                // Closing the active preview may select the previously opened
                // XLSX tab. Close remaining native tabs through the same UI path.
                let index = entity.read(cx).model.active_tab();
                if entity.read(cx).model.active_native_document().is_some() {
                    entity.update(cx, |view, cx| {
                        if let Some(index) = index { view.close_legacy_preview_tab(index, cx); }
                    });
                    return Ok(false);
                }
                if live.is_some() { return Ok(false); }
                println!("PREVIEW_PASS close tabs releases all native windows");
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.alera-no-preview-20261206"), true, window, cx));
            }
            8 => {
                if !window.has_active_dialog(cx) { return Ok(false); }
                if live.is_some() || entity.read(cx).model.active_native_document().is_some() {
                    return fail("unregistered handler created preview");
                }
                println!("PREVIEW_PASS missing handler uses original platform dialog");
                window.close_dialog(cx);
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("internet.docx"), true, window, cx));
            }
            9 => {
                if !window.has_active_dialog(cx) { return Ok(false); }
                if live.is_some() || entity.read(cx).model.active_native_document().is_some() {
                    return fail("marked document created preview");
                }
                println!("PREVIEW_PASS marked file uses original platform dialog");
                window.close_dialog(cx);
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.docx"), true, window, cx));
            }
            10 => {
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready) { return Ok(false); }
                entity.update(cx, |view, cx| {
                    view.show_document_find_action(&ShowDocumentFind, window, cx);
                    let input = view.native_document_preview.borrow().find.as_ref().unwrap().input.clone();
                    input.update(cx, |input, cx| input.set_value("Alera", window, cx));
                });
            }
            11 => {
                entity.update(cx, |view, cx| view.run_document_find(window, cx));
            }
            12 => {
                {
                    let view = entity.read(cx);
                    let surface = view.native_document_preview.borrow();
                    let Some(find) = surface.find.as_ref() else { return fail("missing DOCX find session"); };
                    if let Some(error) = find.error { return Err(format!("DOCX search: {error:?}")); }
                    let Some(result) = &find.result else { return Ok(false); };
                    if result.total != 1 || result.hits[0].location != "Document · Paragraph 1"
                        || result.hits[0].matched != "Alera" { return fail("DOCX find result mismatch"); }
                }
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready) { return Ok(false); }
                println!("SEARCH_PASS DOCX shared search and native preview coexist");
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.xlsx"), true, window, cx));
            }
            13 => {
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready ||
                    s.0.file_name().and_then(|name| name.to_str()) != Some("sample.xlsx")) { return Ok(false); }
                if entity.read(cx).native_document_preview.borrow().find.is_some() {
                    return fail("old document find session survived tab switch");
                }
                println!("SEARCH_PASS document switch retires old find session");
                entity.update(cx, |view, cx| {
                    view.open_document_find(window, cx);
                    let input = view.native_document_preview.borrow().find.as_ref().unwrap().input.clone();
                    input.update(cx, |input, cx| input.set_value("123", window, cx));
                });
            }
            14 => {
                entity.update(cx, |view, cx| view.run_document_find(window, cx));
            }
            15 => {
                {
                    let view = entity.read(cx);
                    let surface = view.native_document_preview.borrow();
                    let Some(find) = surface.find.as_ref() else { return fail("missing XLSX find session"); };
                    if let Some(error) = find.error { return Err(format!("XLSX search: {error:?}")); }
                    let Some(result) = &find.result else { return Ok(false); };
                    if result.total != 2 || result.hits.len() != 2 || result.hits[0].location != "Preview!B1"
                        || result.hits[0].matched != "123" { return fail("XLSX find result mismatch"); }
                    let Some(data) = result.hits[0].cell_context.as_ref() else { return fail("missing XLSX cell context"); };
                    if !data.valid_for("Preview!B1") || data.selected_row != 0 || data.selected_column != 1
                        || data.values[0] != "Alera" || data.values[1] != "123" {
                        return fail("XLSX context coordinates or neighbors mismatch");
                    }
                }
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready) { return Ok(false); }
                println!("SEARCH_PASS XLSX cell result and native preview coexist");
                CELL_CLIPBOARD_PROBE.with(|probe| *probe.borrow_mut() = Some(CellClipboardProbe::default()));
                self.old_anchor = live.as_ref().map(|s| s.2);
                self.old_worker = live.as_ref().map(|s| s.3);
                entity.update(cx, |view, cx| {
                    view.native_document_preview.borrow_mut().find.as_mut().unwrap().cell_context_expanded = true;
                    cx.notify();
                });
            }
            16 | 17 | 18 => {
                let Some((_, status, anchor, pid, _, visible)) = live else { return Ok(false); };
                if !visible || status != WorkerStatus::Ready { return Ok(false); }
                if Some(anchor) != self.old_anchor || Some(pid) != self.old_worker {
                    return fail("cell context navigation restarted Office preview");
                }
                {
                    let view = entity.read(cx);
                    let surface = view.native_document_preview.borrow();
                    let Some(find) = surface.find.as_ref() else { return fail("missing expanded XLSX find session"); };
                    if !find.cell_context_expanded { return fail("cell context collapsed during navigation"); }
                    if self.copy_stage == 0 && find.cell_context_selection.is_some() { return fail("cell selection persisted across search hit"); }
                    let expected_index = if self.step == 17 { 1 } else { 0 };
                    if find.index != expected_index { return fail("XLSX result index mismatch"); }
                    let Some(hit) = find.result.as_ref().and_then(|r| r.hits.get(find.index)) else {
                        return fail("missing current XLSX result");
                    };
                    let Some(data) = hit.cell_context.as_ref().filter(|c| c.valid_for(&hit.location)) else {
                        return fail("invalid current XLSX cell context");
                    };
                    if self.step == 17 {
                        if hit.location != "O'Brien 2026!D8"
                            || data.sheet != "O'Brien 2026" || !data.hidden_sheet
                            || data.first_row != 7 || data.first_column != 3
                            || data.selected_row != 1 || data.selected_column != 1
                            || data.values[3] != "Neighbor" || data.values[4] != "123"
                            || data.excel_reference().as_deref() != Some("'O''Brien 2026'!$D$8") {
                            return fail("hidden sheet context or escaped reference mismatch");
                        }
                    } else if hit.location != "Preview!B1" || data.hidden_sheet
                        || data.excel_reference().as_deref() != Some("'Preview'!$B$1") {
                        return fail("visible sheet context or reference mismatch");
                    }
                }
                if self.step == 18 {
                    CELL_CLIPBOARD_PROBE.with(|probe| *probe.borrow_mut() = None);
                    println!("CELL_CONTEXT_PASS previous hit restores visible sheet reference and same worker");
                    entity.update(cx, |view, cx| view.close_document_find(window, cx));
                } else {
                    let (probe_id, selected, matched, offset) = if self.step == 16 {
                        ("first-neighbor", "'Preview'!$A$1", "'Preview'!$B$1", (0, 0))
                    } else {
                        ("last-blank", "'O''Brien 2026'!$E$9", "'O''Brien 2026'!$D$8", (2, 2))
                    };
                    if self.copy_stage == 0 {
                        if !cell_clipboard_probe_writes(&[]) {
                            return fail("clipboard changed without explicit copy");
                        }
                        {
                            let view = entity.read(cx);
                            let surface = view.native_document_preview.borrow();
                            let find = surface.find.as_ref().ok_or("missing find session")?;
                            if find.selected_context_reference().as_deref() != Some(matched) {
                                return fail("search navigation did not reset selected reference");
                            }
                        }
                        if !cell_clipboard_probe_click(probe_id, window, cx) { return Ok(false); }
                        self.copy_stage = 1;
                        return Ok(false);
                    } else if self.copy_stage == 1 {
                        {
                            let view = entity.read(cx);
                            let surface = view.native_document_preview.borrow();
                            let find = surface.find.as_ref().ok_or("missing find session")?;
                            if find.cell_context_selection != Some(offset)
                                || find.selected_context_reference().as_deref() != Some(selected)
                                || !cell_clipboard_probe_writes(&[]) {
                                return fail("cell click did not select the expected cell, or copied implicitly");
                            }
                        }
                        if !cell_clipboard_probe_click("copy-selected", window, cx) { return Ok(false); }
                        self.copy_stage = 2;
                        return Ok(false);
                    } else if self.copy_stage == 2 {
                        if !cell_clipboard_probe_writes(&[selected]) {
                            return fail("selected reference button copied the wrong payload");
                        }
                        if !cell_clipboard_probe_click("copy-match-reference", window, cx) { return Ok(false); }
                        self.copy_stage = 3;
                        return Ok(false);
                    } else {
                        if !cell_clipboard_probe_writes(&[selected, matched]) {
                            return fail("original match reference button copied the wrong payload");
                        }
                        entity.update(cx, |view, _| -> Result<(), String> {
                            let mut surface = view.native_document_preview.borrow_mut();
                            let find = surface.find.as_mut().ok_or("missing find session")?;
                            if find.select_context_cell(3, 0)
                                || find.selected_context_reference().as_deref() != Some(selected) {
                                return Err("invalid offset changed cell selection".into());
                            }
                            Ok(())
                        })?;
                        if self.step == 16 {
                            println!("CELL_CONTEXT_PASS B1 and adjacent cells, expanded grid retains native preview");
                            println!("CELL_CONTEXT_PASS independent adjacent cell selection and reference");
                            println!("CELL_CLIPBOARD_PASS visible-sheet cell click and separate selected/matched copy buttons");
                        } else {
                            println!("CELL_CONTEXT_PASS next hit on hidden sheet, escaped reference and same worker");
                            println!("CELL_CONTEXT_PASS hidden sheet blank cell reference and selection reset");
                            println!("CELL_CLIPBOARD_PASS hidden-sheet blank cell click and escaped selected/matched copy buttons");
                        }
                        // Clear captured paint geometry before the next sheet is rendered.
                        CELL_CLIPBOARD_PROBE.with(|probe| *probe.borrow_mut() = Some(CellClipboardProbe::default()));
                        self.copy_stage = 0;
                        let delta = if self.step == 16 { 1 } else { -1 };
                        entity.update(cx, |view, cx| view.step_document_find(delta, cx));
                    }

                }
            }
            19 => {
                if entity.read(cx).native_document_preview.borrow().find.is_some() {
                    return fail("XLSX find session not closed");
                }
                let Some((_, status, anchor, pid, _, visible)) = live else { return Ok(false); };
                if !visible || status != WorkerStatus::Ready { return Ok(false); }
                if Some(anchor) != self.old_anchor || Some(pid) != self.old_worker {
                    return fail("closing cell context restarted Office preview");
                }
                println!("SEARCH_PASS close find preserves native preview");
                entity.update(cx, |view, cx| view.click_explorer_file(&root.join("sample.docx"), true, window, cx));
            }
            20 => {
                let Some((path, status, anchor, pid, _, visible)) = live else { return Ok(false); };
                if !visible || status != WorkerStatus::Ready ||
                    path.file_name().and_then(|s| s.to_str()) != Some("sample.docx") { return Ok(false); }
                let mut rect = RECT::default();
                unsafe { GetWindowRect(HWND(anchor as *mut _), &mut rect) }.map_err(|e| e.to_string())?;
                let cap = (960.0 * window.scale_factor()) as i32;
                if rect.right - rect.left > cap + 1 { return fail("centered DOCX viewport exceeds reading width"); }
                self.centered_rect = Some(rect);
                self.old_anchor = Some(anchor);
                self.old_worker = Some(pid);
                entity.update(cx, |view, cx| {
                    view.native_document_preview.borrow_mut().full_width = true;
                    cx.notify();
                });
            }
            21 => {
                let Some((_, status, anchor, pid, _, visible)) = live else { return Ok(false); };
                if !visible || status != WorkerStatus::Ready { return Ok(false); }
                if Some(anchor) != self.old_anchor || Some(pid) != self.old_worker {
                    return fail("fit width restarted native preview");
                }
                let mut rect = RECT::default();
                unsafe { GetWindowRect(HWND(anchor as *mut _), &mut rect) }.map_err(|e| e.to_string())?;
                let centered = self.centered_rect.unwrap();
                // Both modes retain the same center, within physical rounding.
                if (rect.left + rect.right - centered.left - centered.right).abs() > 2
                    || rect.right - rect.left < centered.right - centered.left {
                    return fail("fit width changed center or reduced width");
                }
                if rect.right - rect.left == centered.right - centered.left {
                    return Ok(false);
                }
                println!("CENTER_PASS centered width={} full width={} same anchor and worker", centered.right-centered.left, rect.right-rect.left);
                entity.update(cx, |view, cx| {
                    view.native_document_preview.borrow_mut().full_width = false;
                    cx.notify();
                });
            }
            22 => {
                let Some((_, status, anchor, pid, _, visible)) = live else { return Ok(false); };
                if !visible || status != WorkerStatus::Ready { return Ok(false); }
                if Some(anchor) != self.old_anchor || Some(pid) != self.old_worker {
                    return fail("centering restarted native preview");
                }
                let mut rect = RECT::default();
                unsafe { GetWindowRect(HWND(anchor as *mut _), &mut rect) }.map_err(|e| e.to_string())?;
                let centered = self.centered_rect.unwrap();
                if rect.left != centered.left || rect.right != centered.right { return Ok(false); }
                println!("CENTER_PASS restored centered layout without reopening");
                if std::env::var("ALERA_GPUI_NATIVE_NAVIGATION_SMOKE").as_deref() != Ok("1") {
                    return Ok(true);
                }
                let fixtures = PathBuf::from(std::env::var_os("ALERA_GPUI_NATIVE_PREVIEW_FIXTURES")
                    .ok_or("missing navigation fixtures")?);
                std::fs::copy(fixtures.join("uia-navigation.docx"), root.join("uia-navigation.docx"))
                    .map_err(|e| e.to_string())?;
                entity.update(cx, |view,cx| view.click_explorer_file(&root.join("uia-navigation.docx"),true,window,cx));
            }
            23 => {
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready ||
                    s.0.file_name().and_then(|name|name.to_str()) != Some("uia-navigation.docx")) { return Ok(false); }
                let anchor = HWND(live.as_ref().unwrap().2 as *mut _);
                // WS_VISIBLE on a child alone is not sufficient for UIA.
                if !unsafe { IsWindowVisible(anchor).as_bool() } {
                    return fail("navigation smoke requires a visible parent window");
                }
                println!("UIA_NAVIGATION_PASS actual window hierarchy visible");
                entity.update(cx, |view,cx| {
                    view.open_document_find(window,cx);
                    let input = view.native_document_preview.borrow().find.as_ref().unwrap().input.clone();
                    input.update(cx, |input,cx| input.set_value("AleraNavigationTarget03",window,cx));
                });
            }
            24 => {
                entity.update(cx, |view,cx| view.run_document_find(window,cx));
            }
            25 | 26 | 27 => {
                let test_highlight = std::env::var("ALERA_GPUI_NATIVE_HIGHLIGHT_SMOKE").as_deref() == Ok("1");
                let mark_visible = if test_highlight {
                    if let Some(live) = live.as_ref() { preview_smoke_highlight(live.2)? } else { false }
                } else { false };
                self.saw_highlight |= mark_visible;
                let next = {
                    let view = entity.read(cx);
                    let surface = view.native_document_preview.borrow();
                    let Some(find) = surface.find.as_ref() else { return fail("missing navigation find session"); };
                    if let Some(error) = find.error { return Err(format!("navigation search: {error:?}")); }
                    let Some(result) = &find.result else { return Ok(false); };
                    if result.total != 2 { return fail("navigation fixture expected two matches"); }
                    let status = find.navigation.status();
                    if matches!(status, NavigationStatus::Pending | NavigationStatus::Idle) { return Ok(false); }
                    if status != NavigationStatus::Located { return Err(format!("Word navigation failed: {status:?}")); }
                    if test_highlight {
                        if !self.saw_highlight || mark_visible { return fail("Word highlight did not appear and retire"); }
                        self.saw_highlight = false;
                        println!("UIA_HIGHLIGHT_PASS transient child bounds, alpha and cleanup");
                    }
                    let expected = if self.step == 26 { "Document · Paragraph 160" } else { "Document · Paragraph 110" };
                    if result.hits[find.index].location != expected { return fail("navigation result index mismatch"); }
                    println!("UIA_NAVIGATION_PASS {expected} verified visible");
                    if self.step == 25 { 1 } else if self.step == 26 { -1 } else { 0 }
                };
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready) { return Ok(false); }
                if next == 0 {
                    entity.update(cx, |view,cx| view.close_document_find(window,cx));
                } else {
                    entity.update(cx, |view,cx| view.step_document_find(next,cx));
                }
            }
            28 => {
                if entity.read(cx).native_document_preview.borrow().find.is_some() { return fail("navigation find session not closed"); }
                if live.as_ref().is_none_or(|s| !s.5 || s.1 != WorkerStatus::Ready) { return Ok(false); }
                println!("UIA_NAVIGATION_PASS close preserves original preview");
                return Ok(true);
            }
            _ => return fail("unknown smoke step"),
        }
        self.step += 1;
        self.since = Instant::now();
        Ok(false)
    }
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
fn preview_smoke_highlight(anchor: usize) -> Result<bool, String> {
    use windows::{core::BOOL, Win32::{
        Foundation::{COLORREF, LPARAM},
        UI::WindowsAndMessaging::{
            EnumChildWindows, GetClassNameW, GetLayeredWindowAttributes, GetParent,
            GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
            IsWindowVisible, GWL_EXSTYLE, GW_CHILD, LWA_ALPHA,
            LAYERED_WINDOW_ATTRIBUTES_FLAGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
        },
    }};
    unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> BOOL {
        let list = &mut *(param.0 as *mut Vec<HWND>);
        let mut name = [0u16; 128];
        let n = GetClassNameW(hwnd, &mut name).max(0) as usize;
        if String::from_utf16_lossy(&name[..n]) == "AleraWordSearchHighlight" &&
            IsWindowVisible(hwnd).as_bool() { list.push(hwnd); }
        BOOL::from(list.len() <= 32)
    }
    unsafe {
        let anchor = HWND(anchor as *mut _);
        let Ok(host) = GetWindow(anchor, GW_CHILD) else { return Ok(false); };
        let mut marks = Vec::<HWND>::new();
        let _ = EnumChildWindows(Some(host), Some(collect), LPARAM((&mut marks as *mut Vec<HWND>) as isize));
        let mut host_bounds = RECT::default();
        GetWindowRect(host, &mut host_bounds).map_err(|e|e.to_string())?;
        let mut host_pid = 0;
        GetWindowThreadProcessId(host, Some(&mut host_pid));
        for mark in &marks {
            let mut bounds = RECT::default();
            let mut pid = 0;
            GetWindowThreadProcessId(*mark, Some(&mut pid));
            GetWindowRect(*mark,&mut bounds).map_err(|e|e.to_string())?;
            let ex = GetWindowLongW(*mark,GWL_EXSTYLE) as u32;
            let expected = (WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT).0;
            let mut key = COLORREF(0);
            let mut alpha = 0u8;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            GetLayeredWindowAttributes(*mark,Some(&mut key),Some(&mut alpha),Some(&mut flags))
                .map_err(|e|e.to_string())?;
            if GetParent(*mark).ok() != Some(host) || pid == 0 || pid == host_pid || pid == std::process::id()
                || ex & expected != expected || alpha != 85 || flags.0 & LWA_ALPHA.0 == 0 ||
                bounds.left < host_bounds.left || bounds.top < host_bounds.top ||
                bounds.right > host_bounds.right || bounds.bottom > host_bounds.bottom ||
                bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                return Err("invalid native highlight geometry or ownership".into());
            }
        }
        Ok(!marks.is_empty())
    }
}

use alera_native_preview::document_search::{supports_search, SearchError, SearchQuery, SearchResult};
use alera_native_preview::SearchJob;
use alera_native_preview::document_navigation::{supports_navigation, NavigationController, NavigationHit, NavigationStatus};
use gpui_kit::component::input::{Input, InputEvent, InputState};

actions!(alera_gpui_native_document_find, [ShowDocumentFind, CloseDocumentFind, NextDocumentMatch, PreviousDocumentMatch]);

pub(super) fn bind_document_find_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-f", ShowDocumentFind, Some("AleraGpuiExplorer")),
        KeyBinding::new("ctrl-f", ShowDocumentFind, Some("AleraGpuiNativeDocumentFind")),
        KeyBinding::new("ctrl-f", ShowDocumentFind, Some("AleraGpuiNativeDocumentFind > Input")),
        KeyBinding::new("escape", CloseDocumentFind, Some("AleraGpuiNativeDocumentFind")),
        KeyBinding::new("escape", CloseDocumentFind, Some("AleraGpuiNativeDocumentFind > Input")),
        KeyBinding::new("f3", NextDocumentMatch, Some("AleraGpuiNativeDocumentFind")),
        KeyBinding::new("shift-f3", PreviousDocumentMatch, Some("AleraGpuiNativeDocumentFind")),
        KeyBinding::new("f3", NextDocumentMatch, Some("AleraGpuiNativeDocumentFind > Input")),
        KeyBinding::new("shift-f3", PreviousDocumentMatch, Some("AleraGpuiNativeDocumentFind > Input")),
    ]);
}

struct DocumentFind {
    target: Target,
    input: Entity<InputState>,
    _subscription: gpui::Subscription,
    case_sensitive: bool,
    job: Option<SearchJob>,
    result: Option<SearchResult>,
    error: Option<SearchError>,
    index: usize,
    navigation: NavigationController,
    waiting_for_preview: bool,
    cell_context_expanded: bool,
    cell_context_selection: Option<(usize, usize)>,
}

impl DocumentFind {
    fn clear(&mut self) {
        // Dropping the job cancels its supervisor, not the Office preview.
        self.navigation.cancel();
        self.waiting_for_preview = false;
        self.job = None;
        self.result = None;
        self.error = None;
        self.index = 0;
        self.cell_context_expanded = false;
        self.cell_context_selection = None;
    }
    fn poll(&mut self) -> bool {
        let Some(reply) = self.job.as_ref().and_then(SearchJob::poll) else { return false; };
        self.job = None;
        self.result = reply.result;
        self.error = reply.error;
        self.index = 0;
        self.cell_context_selection = None;
        self.locate();
        true
    }
    fn locate(&mut self) {
        self.navigation.cancel();
        self.waiting_for_preview = supports_navigation(&self.target.path)
            && self.result.as_ref().and_then(|r| r.hits.get(self.index)).is_some();
    }
    fn start_location(&mut self) -> bool {
        if !self.waiting_for_preview { return false; }
        self.waiting_for_preview = false;
        if let Some(hit) = self.result.as_ref().and_then(|r| r.hits.get(self.index)) {
            self.navigation.request(NavigationHit::from(hit));
        }
        true
    }
    fn current_cell_context(&self) -> Option<&alera_native_preview::document_search::CellContext> {
        if !self.cell_context_expanded { return None; }
        let hit = self.result.as_ref()?.hits.get(self.index)?;
        hit.cell_context.as_ref().filter(|c| c.valid_for(&hit.location))
    }
    fn select_context_cell(&mut self, row: usize, column: usize) -> bool {
        if row >= 3 || column >= 3 || self.current_cell_context().is_none() { return false; }
        self.cell_context_selection = Some((row, column));
        true
    }
    fn selected_context_reference(&self) -> Option<String> {
        let data = self.current_cell_context()?;
        let (row, column) = self.cell_context_selection.unwrap_or((data.selected_row, data.selected_column));
        data.excel_reference_at(row, column)
    }
    fn step(&mut self, delta: i32) {
        let count = self.result.as_ref().map_or(0, |result| result.hits.len());
        if count != 0 {
            self.index = (self.index as i32 + delta).rem_euclid(count as i32) as usize;
            self.cell_context_selection = None;
            self.locate();
        }
    }
}

impl Workbench {
    pub(super) fn show_document_find_action(
        &mut self, _: &ShowDocumentFind, window: &mut Window, cx: &mut Context<Self>,
    ) {
        self.open_document_find(window, cx);
    }

    fn open_document_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        if !self.explorer_preview_active || self.native_web_preview_overlay_is_open(window, cx) { return; }
        let Some(target) = self.native_document_target().filter(|target| supports_search(&target.path)) else { return; };
        let existing = self.native_document_preview.borrow().find.as_ref()
            .filter(|find| find.target == target).map(|find| find.input.clone());
        let input = if let Some(input) = existing {
            input
        } else {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr(locale, "Find in document")));
            let subscription = cx.subscribe_in(&input, window, |view: &mut Workbench, input, event: &InputEvent, window, cx| {
                let current = view.native_document_preview.borrow().find.as_ref()
                    .is_some_and(|find| find.input == *input);
                if !current { return; }
                match event {
                    InputEvent::Change => {
                        if let Some(find) = view.native_document_preview.borrow_mut().find.as_mut() { find.clear(); }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => view.run_document_find(window, cx),
                    _ => {}
                }
            });
            self.native_document_preview.borrow_mut().find = Some(DocumentFind {
                target, input: input.clone(), _subscription: subscription, case_sensitive: false,
                job: None, result: None, error: None, index: 0, navigation: NavigationController::default(),
                waiting_for_preview: false,
                cell_context_expanded: false,
                cell_context_selection: None,
            });
            input
        };
        window.focus(&input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn run_document_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.explorer_preview_active || self.native_web_preview_overlay_is_open(window, cx) { return; }
        let Some(target) = self.native_document_target() else { return; };
        let Some(input) = self.native_document_preview.borrow().find.as_ref()
            .filter(|find| find.target == target && find.job.is_none())
            .map(|find| find.input.clone()) else { return; };
        if input.update(cx, |input, cx| gpui::EntityInputHandler::marked_text_range(input, window, cx).is_some()) {
            return;
        }
        let query = input.read(cx).value().to_string();
        let mut surface = self.native_document_preview.borrow_mut();
        let Some(find) = surface.find.as_mut().filter(|find| find.target == target) else { return; };
        find.clear();
        let request = SearchQuery { query, case_sensitive: find.case_sensitive };
        let job = std::env::current_exe().map_err(|_| SearchError::WorkerUnavailable)
            .and_then(|exe| SearchJob::start(exe, target.root, target.path, request));
        match job { Ok(job) => find.job = Some(job), Err(error) => find.error = Some(error) }
        drop(surface);
        cx.notify();
    }

    fn close_document_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.native_document_preview.borrow().find.as_ref().map(|find| find.input.clone());
        if let Some(input) = input {
            if input.update(cx, |input, cx| gpui::EntityInputHandler::marked_text_range(input, window, cx).is_some()) {
                return;
            }
        }
        self.native_document_preview.borrow_mut().find = None;
        window.focus(&self.explorer_keyboard_focus, cx);
        cx.notify();
    }

    fn step_document_find(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some(find) = self.native_document_preview.borrow_mut().find.as_mut() { find.step(delta); }
        cx.notify();
    }

    fn render_document_find(&mut self, target: &Target, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        if !supports_search(&target.path) { return div().into_any_element(); }
        let snapshot = self.native_document_preview.borrow().find.as_ref()
            .filter(|find| &find.target == target).map(|find| {
                let total = find.result.as_ref().map(|result| result.total);
                let count = find.result.as_ref().map_or(0, |result| result.hits.len());
                let hit = find.result.as_ref().and_then(|result| result.hits.get(find.index)).cloned();
                (find.input.clone(), find.case_sensitive, find.job.is_some(), find.error, find.index, total, count, hit, find.navigation.status(), find.waiting_for_preview, find.cell_context_expanded, find.cell_context_selection)
            });
        let Some((input, case_sensitive, busy, error, index, total, count, hit, navigation, waiting_for_preview, cell_context_expanded, cell_context_selection)) = snapshot else {
            return div().flex().justify_end().px_3().py_1().child(
                native_components::compact_action("native-document-find-open", tr(locale, "Find in document (Ctrl+F)"), true)
                    .on_click(cx.listener(|view, _, window, cx| view.open_document_find(window, cx)))
            ).into_any_element();
        };
        let status = if busy { "Searching document…".to_owned() }
            else if let Some(error) = error { error.message().to_owned() }
            else if let Some(total) = total {
                if total == 0 { "No matches".into() }
                else { format!("{}/{} · {} matches", index + 1, count, total) }
            } else { String::new() };
        let mut panel = div()
            .id("native-document-find-panel")
            .key_context("AleraGpuiNativeDocumentFind")
            .on_action(cx.listener(|view, _: &CloseDocumentFind, window, cx| view.close_document_find(window, cx)))
            .on_action(cx.listener(|view, _: &NextDocumentMatch, _, cx| view.step_document_find(1, cx)))
            .on_action(cx.listener(|view, _: &PreviousDocumentMatch, _, cx| view.step_document_find(-1, cx)))
            .flex().flex_col().gap_1().px_3().py_1()
            .bg(rgb(TOOLBAR)).border_b_1().border_color(rgb(BORDER))
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().child(Input::new(&input).w_full()))
                .child(native_components::compact_action("native-document-find-case", "Aa", true)
                    .when(case_sensitive, |button| button.bg(rgb(BORDER)))
                    .on_click(cx.listener(|view, _, _, cx| {
                        if let Some(find) = view.native_document_preview.borrow_mut().find.as_mut() {
                            find.case_sensitive = !find.case_sensitive;
                            find.clear();
                        }
                        cx.notify();
                    })))
                .child(native_components::compact_action("native-document-find-submit", if busy {tr(locale, "Cancel search")} else {tr(locale, "Find")}, true)
                    .on_click(cx.listener(|view, _, window, cx| {
                        let mut surface = view.native_document_preview.borrow_mut();
                        if let Some(find) = surface.find.as_mut().filter(|find| find.job.is_some()) {
                            find.clear();
                            find.error = Some(SearchError::Canceled);
                            drop(surface);
                            cx.notify();
                        } else {
                            drop(surface);
                            view.run_document_find(window, cx);
                        }
                    })))
                .child(native_components::compact_action("native-document-find-close", tr(locale, "Close"), true)
                    .on_click(cx.listener(|view, _, window, cx| view.close_document_find(window, cx)))))
            .when(!status.is_empty(), |panel| panel.child(div().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &status)))
                .when(count != 0, |row| row
                    .child(native_components::compact_action("native-document-find-prev", tr(locale, "Previous"), true)
                        .on_click(cx.listener(|view, _, _, cx| view.step_document_find(-1, cx))))
                    .child(native_components::compact_action("native-document-find-next", tr(locale, "Next"), true)
                        .on_click(cx.listener(|view, _, _, cx| view.step_document_find(1, cx)))))));
        if let Some(hit) = hit {
            let cell_context = hit.cell_context.as_ref().filter(|data| data.valid_for(&hit.location)).cloned();
            let cell_reference = cell_context.as_ref().and_then(|data| data.excel_reference());
            let start = hit.before.len();
            let end = start + hit.matched.len();
            let text = format!("{}{}{}", hit.before, hit.matched, hit.after);
            let copy = format!("{}\n{}", hit.location, text);
            let styled = gpui::StyledText::new(text).with_highlights([(
                start..end, gpui::HighlightStyle {
                    color: Some(rgb(0x201800).into()),
                    background_color: Some(rgb(0xf5ca65).into()),
                    font_weight: Some(gpui::FontWeight::BOLD),
                    ..Default::default()
                }
            )]);
            panel = panel
                .child(div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(hit.location))
                    .when_some(cell_reference, |row, reference| row.child(
                        cell_reference_button("copy-match-reference",
                            native_components::compact_action("native-document-find-copy-cell-reference", tr(locale, "Copy cell reference"), true)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    write_cell_reference(reference.clone(), cx);
                                })))))
                    .child(native_components::compact_action("native-document-find-copy", tr(locale, "Copy match"), true)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        }))))
                .child(div().max_h(px(72.0)).overflow_hidden().text_sm().child(styled))
                .when(total.is_some_and(|total| total > count), |panel| panel.child(
                    div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Showing the first 300 matches."))))
                .when(supports_navigation(&target.path), |panel| panel.child(div().flex().items_center().gap_2()
                    .child(div().flex_1().min_w_0().text_xs().text_color(rgb(MUTED))
                        .child(if waiting_for_preview { tr(locale, "Loading native document preview…") }
                            else if navigation == NavigationStatus::Idle { tr(locale, "Word navigation is available for uniquely verified body text.") } else { tr(locale, navigation.message()) }))
                    .child(native_components::compact_action("native-document-find-locate", tr(locale, "Locate"), true)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Some(find) = view.native_document_preview.borrow_mut().find.as_mut() { find.locate(); }
                            cx.notify();
                        })))))
                .when(cell_context.is_some(), |panel| panel.child(div().flex().justify_end().child(
                        native_components::compact_action("native-document-find-cell-context",
                            if cell_context_expanded { tr(locale, "Hide cells") } else { tr(locale, "View cells") }, true)
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(find) = view.native_document_preview.borrow_mut().find.as_mut() {
                                    find.cell_context_expanded = !find.cell_context_expanded;
                                    find.cell_context_selection = None;
                                }
                                cx.notify();
                            }))
                    )));
            if cell_context_expanded {
                if let Some(data) = cell_context.as_ref() {
                    panel = panel.child(render_cell_context_grid(data, cell_context_selection, input.clone(), index, cx));
                }
            }
        }
        panel.into_any_element()
    }
}

fn render_cell_context_grid(
    data: &alera_native_preview::document_search::CellContext,
    selection: Option<(usize, usize)>,
    input: Entity<InputState>,
    hit_index: usize,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let locale = crate::native_ui_language::ui_locale(cx);
    let chosen = selection.unwrap_or((data.selected_row, data.selected_column));
    let reference = data.excel_reference_at(chosen.0, chosen.1);
    let address = format!("{}{}",
        alera_native_preview::document_search::CellContext::column_name(data.first_column + chosen.1 as u32),
        data.first_row + chosen.0 as u32);
    let cell = |value: String, header: bool, selected: bool| {
        div().h(px(25.)).min_w_0().overflow_hidden().px_1().flex().items_center()
            .border_1().border_color(rgb(if selected { 0xd1a247 } else { BORDER }))
            .when(header, |cell| cell.bg(rgb(TOOLBAR)).justify_center())
            .when(selected, |cell| cell.bg(rgb(0xf5ca65)).text_color(rgb(0x201800)))
            .text_xs().child(div().min_w_0().truncate().child(value))
    };
    let mut header = div().flex().child(cell(String::new(),true,false).w(px(58.)).flex_none());
    for column in 0..3 {
        header = header.child(cell(alera_native_preview::document_search::CellContext::column_name(
            data.first_column + column),true,false).flex_1());
    }
    let mut grid = div().id("native-document-cell-context-grid").flex().flex_col()
        .child(div().text_xs().text_color(rgb(MUTED)).truncate().child(tr_message(locale, &format!("Read-only cell context · {}{}",
            data.sheet, if data.hidden_sheet { tr(locale, " · Hidden sheet") } else { String::new() }))))
        .child(header);
    for row in 0..3 {
        let mut line = div().flex().child(cell((data.first_row+row as u32).to_string(),true,false).w(px(58.)).flex_none());
        for column in 0..3 {
            let matched = row == data.selected_row && column == data.selected_column;
            let current = chosen == (row, column);
            let input = input.clone();
            let cell = cell(data.values[row*3+column].clone(),false,matched).flex_1()
                .when(current, |cell| cell.border_color(rgb(0x6ea8fe)))
                .id(format!("native-document-context-cell-{row}-{column}"))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(find) = view.native_document_preview.borrow_mut().find.as_mut() {
                        if find.input == input && find.index == hit_index {
                            find.select_context_cell(row, column);
                        }
                    }
                    cx.notify();
                }));
            #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
            let cell = if cell_clipboard_probe_active() && (row, column) == (0, 0) {
                cell.relative().child(cell_clipboard_probe_canvas("first-neighbor"))
            } else if cell_clipboard_probe_active() && (row, column) == (2, 2) {
                cell.relative().child(cell_clipboard_probe_canvas("last-blank"))
            } else { cell };
            line = line.child(cell);
        }
        grid = grid.child(line);
    }
    grid.child(div().flex().items_center().gap_2()
        .child(div().flex_1().min_w_0().truncate().text_xs().child(tr_message(locale, &format!("Selected cell: {address}"))))
        .when(reference.is_some(), |row| row.child(
            cell_reference_button("copy-selected",
                native_components::compact_action("native-document-copy-selected-cell-reference", tr(locale, "Copy selected cell reference"), true)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let reference = view.native_document_preview.borrow().find.as_ref()
                            .filter(|find| find.input == input && find.index == hit_index)
                            .and_then(DocumentFind::selected_context_reference);
                        if let Some(reference) = reference {
                            write_cell_reference(reference, cx);
                        }
                    }))))))
        .child(div().text_xs().text_color(rgb(MUTED))
        .child(tr(locale, "Stored values, not Excel formatting. Office preview stays unchanged."))).into_any_element()
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    #[test]
    fn pictures_are_drawn_by_gpui_and_documents_are_not() {
        for name in ["a.png", "b.JPG", "c.jpeg", "d.gif", "e.webp", "f.bmp", "g.ico"] {
            assert!(is_picture(Path::new(name)), "{name}");
        }
        for name in ["a.pdf", "b.tif", "c.svg", "d.docx", "png", "e.zip"] {
            assert!(!is_picture(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn only_a_marked_file_is_called_downloaded() {
        let path = std::env::temp_dir().join(format!("alera-web-mark-{}.pdf", std::process::id()));
        std::fs::write(&path, b"sample").unwrap();
        let reason = Unavailable::UntrustedSource;
        assert_eq!(refusal_reason(&path, reason), reason.message());
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(PathBuf::from(stream), b"[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert!(refusal_reason(&path, reason).starts_with("This file was downloaded"));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn every_reason_is_translated() {
        use alera_gpui_desktop::native_i18n::{tr_message, UiLocale};
        for reason in [
            Unavailable::UnsupportedPlatform,
            Unavailable::InvalidSource,
            Unavailable::UntrustedSource,
            Unavailable::MissingHandler,
            Unavailable::InvalidViewport,
            Unavailable::ActivationFailed,
            Unavailable::WorkerTimeout,
            Unavailable::WorkerExited,
        ] {
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                assert_ne!(tr_message(locale, reason.message()), reason.message());
            }
        }
    }
}
