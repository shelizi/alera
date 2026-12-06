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
    generation: u64,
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
}
pub(super) type SharedSurface = Rc<RefCell<Surface>>;

enum Place {
    Pending,
    Ready,
    Hidden,
    Failed(Unavailable),
}
impl Surface {
    fn prepare(&mut self, desired: Option<Target>, blocked: bool) {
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
            WorkerStatus::Ready => { live.anchor.hide(); Place::Pending }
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
        Some(Target {
            root: self.model.root().to_path_buf(),
            path: self.model.active_native_document()?.to_path_buf(),
            generation: self.workspace_generation,
        })
    }
    /// Keep the native child hidden under application overlays. Kit dialogs
    /// and sheets use the same main HWND, so ordinary z-order cannot cover it.
    fn native_document_blocked_flags(&self) -> bool {
        self.settings_section.is_some()
            || self.quick_open.is_some()
            || self.explorer_action.is_some()
            || self.explorer_context_menu.is_some()
            || self.sidebar_options_modal_open
            || self.global_agent_inspector.is_some()
            || self.global_agent_maximized
    }
    fn native_document_blocked(&self, window: &mut Window, cx: &mut App) -> bool {
        self.native_document_blocked_flags() || window_overlay_active(window, cx)
    }

    pub(super) fn try_open_native_document_preview(
        &mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool {
        // Association resolution is only a probe; COM activation always runs
        // in a separate worker process. Missing handler takes the old dialog.
        if alera_native_preview::probe(self.model.root(), path).is_err()
            || !self.model.open_native_document(path) {
            return false;
        }
        self.release_primary_center_overlays(PaneSlot::Primary);
        self.mixed_panes.focus_pane(PaneSlot::Primary);
        self.explorer_preview_active = true;
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        self.center_view = CenterView::Editor;
        window.focus(&self.explorer_keyboard_focus, cx);
        cx.notify();
        true
    }

    pub(super) fn prepare_native_document_preview(
        &self, visible: bool, window: &mut Window, cx: &mut Context<Self>,
    ) {
        let target = visible.then(|| self.native_document_target()).flatten();
        let blocked = self.native_document_blocked(window, cx);
        self.native_document_preview.borrow_mut().prepare(target, blocked);
    }

    fn fallback_native_document(&mut self, target: &Target, reason: Unavailable, window: &mut Window, cx: &mut Context<Self>) {
        if !self.explorer_preview_active || self.native_document_target().as_ref() != Some(target) {
            return;
        }
        if let Some(index) = self.model.active_tab() { self.model.close_tab(index); }
        self.explorer_preview_active = !self.model.tabs().is_empty();
        self.native_document_preview.borrow_mut().prepare(None, true);
        // Preserve the established explicit platform-open confirmation and
        // workspace generation check rather than automatically launching Office.
        let message = self.model.external_open_reason(&target.path)
            .unwrap_or_else(|| format!("Native preview unavailable: {reason:?}"));
        self.offer_default_application(target.path.clone(), message, window, cx);
        cx.notify();
    }

    pub(super) fn render_native_document_preview(
        &mut self, window: &mut Window, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(target) = self.native_document_target() else {
            return div().into_any_element();
        };
        let surface = self.native_document_preview.clone();
        let owner = cx.entity().downgrade();
        let live_ready = surface.borrow().live.as_ref().is_some_and(|live|
            live.target == target && live.worker.status() == WorkerStatus::Ready);
        let blocked = self.native_document_blocked(window, cx);
        let message = if blocked { "Document preview paused while an overlay is active" }
            else if live_ready { "Native document preview" }
            else { "Loading native document preview…" };
        div()
            .id("native-document-preview-pane")
            .flex_1().min_h_0().min_w_0().relative().overflow_hidden()
            .bg(rgb(BG))
            .child(div().size_full().flex().items_center().justify_center()
                .text_sm().text_color(rgb(MUTED)).child(message))
            .child(gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let Ok(handle) = HasWindowHandle::window_handle(window) else { return; };
                    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return; };
                    let hwnd = HWND(handle.hwnd.get() as *mut _);
                    let scale = window.scale_factor();
                    let clip = window.content_mask().bounds;
                    let left = f32::from(bounds.origin.x.max(clip.origin.x));
                    let top = f32::from(bounds.origin.y.max(clip.origin.y));
                    let right = f32::from((bounds.origin.x + bounds.size.width).min(clip.origin.x + clip.size.width));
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
            ).absolute().inset_0().size_full())
            .into_any_element()
    }
}

fn window_overlay_active(window: &mut Window, cx: &mut App) -> bool {
    // A native child may own focus in another process. The parent HWND
    // already obeys normal desktop visibility and z-order.
    window.has_active_dialog(cx) || window.has_active_sheet(cx)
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
                let (flags, selected) = {
                    let view = entity.read(cx);
                    (view.native_document_blocked_flags(),
                        view.explorer_preview_active.then(|| view.native_document_target()).flatten())
                };
                let blocked = flags || window_overlay_active(window, cx);
                let (desired, changed, status, applied, failed, running) = {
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
                    (desired, changed, status, applied, failed, s.desired.is_some() || s.live.is_some())
                };
                if !blocked {
                    if let (Some(target), Some(reason)) = (&desired, failed) {
                        let _ = owner.update(cx, |view, cx| view.fallback_native_document(target, reason, window, cx));
                        return false;
                    }
                }
                if running && (changed || status != previous_status || applied != previous_size) {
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

/// Runs only under the existing isolated debug Workbench smoke harness.
/// All files are copied from the generated, non-sensitive QA fixture set.
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) struct PreviewSmoke {
    step: u8,
    since: Instant,
    old_anchor: Option<usize>,
    old_worker: Option<u32>,
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
impl PreviewSmoke {
    pub(super) fn new() -> Self {
        Self { step: 0, since: Instant::now(), old_anchor: None, old_worker: None }
    }

    pub(super) fn tick(
        &mut self,
        root: &Path,
        entity: &Entity<Workbench>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool, String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindow, GetWindowLongW, GetWindowThreadProcessId, IsWindow,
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
                return Ok(true);
            }
            _ => return fail("unknown smoke step"),
        }
        self.step += 1;
        self.since = Instant::now();
        Ok(false)
    }
}
