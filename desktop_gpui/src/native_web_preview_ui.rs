//! OS webviews used only while a web-preview tab is visible in a GPUI pane.
use super::*;
use alera_core::web_preview::{web_preview_file, WebPreviewTarget};
use std::cell::RefCell;
use std::rc::Rc;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use percent_encoding::percent_decode_str;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::borrow::Cow;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::sync::{Arc, Mutex};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use wry::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use wry::http::{Request, Response};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use wry::{dpi::PhysicalPosition, dpi::PhysicalSize, NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

#[cfg(any(target_os = "windows", target_os = "macos"))]
const LOCAL_HTML_POLICY: &str = "default-src 'self' http: https:; script-src 'self' 'unsafe-inline' http: https:; style-src 'self' 'unsafe-inline' http: https:; object-src 'none'; base-uri 'self'; frame-src 'self' http: https:; form-action 'self' http: https:";

#[cfg(any(target_os = "windows", target_os = "macos"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub id: String,
    pub root: PathBuf,
    pub page: WebPreviewTarget,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
#[derive(Debug, Clone)]
struct PageSource {
    root: PathBuf,
    entry: String,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
struct LiveView {
    target: Target,
    token: String,
    view: WebView,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
#[derive(Default)]
pub(super) struct NativeWebPreview {
    desired: [Option<Target>; 2],
    primary: Option<LiveView>,
    secondary: Option<LiveView>,
    failed: [Option<Target>; 2],
    focus_requested: Option<(PaneSlot, String)>,
    context: Option<WebContext>,
    routes: Arc<Mutex<HashMap<String, PageSource>>>,
    page_load_subscribers: Arc<Mutex<Vec<async_channel::Sender<String>>>>,
    profile_dir: Option<PathBuf>,
    blocked: bool,
    errors: [Option<String>; 2],
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(super) type SharedNativeWebPreview = Rc<RefCell<NativeWebPreview>>;

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl NativeWebPreview {
    pub(super) fn new(profile_dir: Option<PathBuf>) -> Self {
        let mut preview = Self::default();
        preview.profile_dir = profile_dir;
        preview
    }

    pub(super) fn subscribe_page_loads(&self) -> async_channel::Receiver<String> {
        let (sender, receiver) = async_channel::unbounded();
        if let Ok(mut subscribers) = self.page_load_subscribers.lock() {
            subscribers.push(sender);
        }
        receiver
    }

    pub(super) fn prepare(
        &mut self,
        primary: Option<Target>,
        secondary: Option<Target>,
        blocked: bool,
    ) {
        self.desired = [primary, secondary];
        self.blocked = blocked;
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            let index = slot_index(slot);
            let desired = self.desired[slot_index(slot)].clone();
            if self
                .focus_requested
                .as_ref()
                .is_some_and(|(requested_slot, id)| {
                    *requested_slot == slot
                        && desired
                            .as_ref()
                            .is_none_or(|target| target.id.as_str() != id.as_str())
                })
            {
                self.focus_requested = None;
            }
            if self.failed[index].as_ref() != desired.as_ref() {
                self.failed[index] = None;
                self.errors[index] = None;
            }
            let removed = {
                let live = self.live_mut(slot);
                live.as_ref()
                    .is_some_and(|view| Some(&view.target) != desired.as_ref())
                    .then(|| live.take())
                    .flatten()
            };
            if let Some(view) = removed {
                let _ = view.view.set_visible(false);
                if let Ok(mut routes) = self.routes.lock() {
                    routes.remove(&view.token);
                }
            }
            if blocked || self.errors[index].is_some() {
                if let Some(view) = self.live_mut(slot).as_ref() {
                    let _ = view.view.set_visible(false);
                }
            }
        }
        if self.desired.iter().all(Option::is_none)
            && self.primary.is_none()
            && self.secondary.is_none()
        {
            self.context = None;
        }
    }

    pub(super) fn place(
        &mut self,
        slot: PaneSlot,
        target: &Target,
        bounds: Bounds<gpui::Pixels>,
        window: &mut Window,
    ) {
        let is_desired = self.desired[slot_index(slot)].as_ref() == Some(target);
        if self.blocked || self.errors[slot_index(slot)].is_some() || !is_desired {
            if let Some(live) = self.live_mut(slot).as_ref() {
                let _ = live.view.set_visible(false);
            }
            return;
        }
        if self.failed[slot_index(slot)].as_ref() == Some(target) {
            return;
        }
        let Some(rect) = native_rect(bounds, window) else {
            if let Some(live) = self.live_mut(slot).as_ref() {
                let _ = live.view.set_visible(false);
            }
            return;
        };
        if self.live_mut(slot).is_none() {
            if let Err(error) = self.create_view(slot, target, window, rect) {
                self.failed[slot_index(slot)] = Some(target.clone());
                self.errors[slot_index(slot)] = Some(error);
                window.refresh();
                return;
            }
        }
        let should_focus = self.focus_requested.as_ref().is_some_and(|(requested_slot, id)| {
            *requested_slot == slot && id == &target.id
        });
        let placement = self
            .live_mut(slot)
            .as_ref()
            .map(|live| live.view.set_bounds(rect).and_then(|_| live.view.set_visible(true)));
        if let Some(Err(error)) = placement {
            self.failed[slot_index(slot)] = Some(target.clone());
            self.errors[slot_index(slot)] = Some(format!("Web preview could not be placed: {error}"));
            window.refresh();
        } else if should_focus {
            if let Some(live) = self.live(slot) {
                let _ = live.view.focus();
            }
            self.focus_requested = None;
        }
    }

    fn create_view(
        &mut self,
        slot: PaneSlot,
        target: &Target,
        window: &Window,
        bounds: Rect,
    ) -> Result<(), String> {
        let profile_dir = self.profile_dir.clone().ok_or_else(|| {
            "Alera's private web-preview data directory is unavailable".to_owned()
        })?;
        std::fs::create_dir_all(&profile_dir).map_err(|error| {
            format!("Alera's private web-preview data directory is unavailable: {error}")
        })?;
        if self.context.is_none() {
            self.context = Some(WebContext::new(Some(profile_dir)));
        }

        let token = uuid::Uuid::new_v4().simple().to_string();
        let source = match &target.page {
            WebPreviewTarget::File(entry) => {
                if web_preview_file(&target.root, entry, entry).is_none() {
                    return Err("HTML file is missing or outside the workspace".to_owned());
                }
                if let Ok(mut routes) = self.routes.lock() {
                    routes.insert(
                        token.clone(),
                        PageSource {
                            root: target.root.clone(),
                            entry: entry.clone(),
                        },
                    );
                } else {
                    return Err("Web preview resource route is unavailable".to_owned());
                }
                preview_protocol_url(slot, &token, entry)
            }
            WebPreviewTarget::Url(url) => url.clone(),
        };
        let scheme = protocol_for_slot(slot).to_owned();
        let routes = self.routes.clone();
        let request_token = token.clone();
        let page_load_subscribers = Arc::clone(&self.page_load_subscribers);
        let page_load_id = target.id.clone();
        let navigation_scheme = scheme.clone();
        let navigation_token = token.clone();
        let builder = WebViewBuilder::new_with_web_context(
            self.context
                .as_mut()
                .expect("web context initialized before builder"),
        )
        .with_custom_protocol(scheme.clone(), move |_, request| {
            serve_workspace_file(&routes, request.uri().path())
        })
        .with_navigation_handler(move |url| {
            allowed_navigation(&url, &navigation_scheme, &navigation_token)
        })
        .with_on_page_load_handler(move |event, _| {
            if !matches!(event, wry::PageLoadEvent::Finished) {
                return;
            }
            if let Ok(mut subscribers) = page_load_subscribers.lock() {
                subscribers.retain(|subscriber| match subscriber.try_send(page_load_id.clone()) {
                    Ok(()) | Err(async_channel::TrySendError::Full(_)) => true,
                    Err(async_channel::TrySendError::Closed(_)) => false,
                });
            }
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_clipboard(false)
        .with_bounds(bounds)
        .with_url(source);
        // Keep GPUI's own drawing out of the web view's child window.
        #[cfg(windows)]
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
            if let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw() {
                // SAFETY: the live window creating this view on its UI thread.
                unsafe { alera_native_preview::clip_native_children(handle.hwnd.get() as usize) };
            }
        }
        let view = match builder.build_as_child(window) {
            Ok(view) => view,
            Err(error) => {
                if let Ok(mut routes) = self.routes.lock() {
                    routes.remove(&token);
                }
                return Err(format!("System webview unavailable: {error}"));
            }
        };
        if matches!(&target.page, WebPreviewTarget::Url(_)) {
            if let Ok(mut routes) = self.routes.lock() {
                routes.remove(&request_token);
            }
        }
        *self.live_mut(slot) = Some(LiveView {
            target: target.clone(),
            token,
            view,
        });
        Ok(())
    }

    pub(super) fn go_back(&self, slot: PaneSlot) {
        if let Some(live) = self.live(slot) {
            let _ = live.view.go_back();
        }
    }

    pub(super) fn go_forward(&self, slot: PaneSlot) {
        if let Some(live) = self.live(slot) {
            let _ = live.view.go_forward();
        }
    }

    pub(super) fn retry(&mut self, slot: PaneSlot) {
        self.failed[slot_index(slot)] = None;
        self.errors[slot_index(slot)] = None;
        if let Some(live) = self.live(slot) {
            let _ = live.view.reload();
        }
    }

    pub(super) fn request_focus(&mut self, slot: PaneSlot, id: &str) {
        self.focus_requested = Some((slot, id.to_owned()));
    }

    pub(super) fn reload_for_saved_path(&self, path: &Path) {
        let Ok(saved) = dunce::canonicalize(path) else {
            return;
        };
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            let Some(live) = self.live(slot) else { continue; };
            if !matches!(&live.target.page, WebPreviewTarget::File(_)) {
                continue;
            }
            if self
                .current_local_file(slot, live)
                .and_then(|path| dunce::canonicalize(path).ok())
                .is_some_and(|previewed| alera_gpui_desktop::editor::same_editor_path(&saved, &previewed))
            {
                let _ = live.view.reload();
            }
        }
    }

    pub(super) fn current_address(&self, slot: PaneSlot) -> Option<String> {
        let live = self.live(slot)?;
        let current_url = live.view.url().ok()?;
        let local_file = self.current_local_file(slot, live);
        web_preview_tabs::current_page_address(
            &live.target.root,
            local_file.as_deref(),
            Some(&current_url),
        )
    }

    pub(super) fn current_default_browser_url(&self, slot: PaneSlot) -> Option<String> {
        let live = self.live(slot)?;
        let current_url = live.view.url().ok()?;
        if let Some(local_file) = self.current_local_file(slot, live) {
            return web_preview_tabs::local_default_browser_url(&local_file);
        }
        WebPreviewTarget::url(&current_url).map(|_| current_url)
    }

    fn current_local_file(&self, slot: PaneSlot, live: &LiveView) -> Option<PathBuf> {
        let current_url = live.view.url().ok()?;
        let requested = local_preview_request(&current_url, slot, &live.token)?;
        let source = self.routes.lock().ok()?.get(&live.token)?.clone();
        web_preview_file(&source.root, &source.entry, &requested)
    }

    pub(super) fn error(&self, slot: PaneSlot) -> Option<&str> {
        self.errors[slot_index(slot)].as_deref()
    }

    fn live(&self, slot: PaneSlot) -> Option<&LiveView> {
        match slot {
            PaneSlot::Primary => self.primary.as_ref(),
            PaneSlot::Secondary => self.secondary.as_ref(),
        }
    }

    fn live_mut(&mut self, slot: PaneSlot) -> &mut Option<LiveView> {
        match slot {
            PaneSlot::Primary => &mut self.primary,
            PaneSlot::Secondary => &mut self.secondary,
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl Drop for NativeWebPreview {
    fn drop(&mut self) {
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            if let Some(live) = self.live_mut(slot).take() {
                let _ = live.view.set_visible(false);
            }
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn slot_index(slot: PaneSlot) -> usize {
    match slot {
        PaneSlot::Primary => 0,
        PaneSlot::Secondary => 1,
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn protocol_for_slot(slot: PaneSlot) -> &'static str {
    match slot {
        PaneSlot::Primary => "alera-preview-primary",
        PaneSlot::Secondary => "alera-preview-secondary",
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn preview_protocol_url(slot: PaneSlot, token: &str, entry: &str) -> String {
    let path = entry
        .split('/')
        .map(|part| {
            percent_encoding::utf8_percent_encode(part, percent_encoding::NON_ALPHANUMERIC)
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("/");
    format!("{}://localhost/{token}/{path}", protocol_for_slot(slot))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn native_rect(bounds: Bounds<gpui::Pixels>, window: &Window) -> Option<Rect> {
    let clip = window.content_mask().bounds;
    let left = f32::from(bounds.origin.x.max(clip.origin.x));
    let top = f32::from(bounds.origin.y.max(clip.origin.y));
    let right = f32::from((bounds.origin.x + bounds.size.width).min(clip.origin.x + clip.size.width));
    let bottom = f32::from((bounds.origin.y + bounds.size.height).min(clip.origin.y + clip.size.height));
    if right <= left || bottom <= top {
        return None;
    }
    let scale = window.scale_factor();
    let x = (left * scale).round() as i32;
    let y = (top * scale).round() as i32;
    let width = ((right - left) * scale).floor().max(1.0) as u32;
    let height = ((bottom - top) * scale).floor().max(1.0) as u32;
    Some(Rect {
        position: PhysicalPosition::new(x, y).into(),
        size: PhysicalSize::new(width, height).into(),
    })
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn allowed_navigation(url: &str, scheme: &str, token: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    if matches!(url.scheme(), "http" | "https") {
        let authority_has_credentials = url
            .as_str()
            .split_once("://")
            .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
            .is_some_and(|authority| authority.contains('@'));
        if url.username().is_empty() && url.password().is_none() && !authority_has_credentials {
            return true;
        }
        return false;
    }
    let same_protocol = url.scheme() == scheme && url.host_str() == Some("localhost");
    let windows_protocol = url.scheme() == "http"
        && url.host_str() == Some(format!("{scheme}.localhost").as_str());
    (same_protocol || windows_protocol)
        && url.path().trim_start_matches('/').split('/').next() == Some(token)
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn local_preview_request(url: &str, slot: PaneSlot, token: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let scheme = protocol_for_slot(slot);
    let custom_scheme = url.scheme() == scheme && url.host_str() == Some("localhost");
    let windows_scheme = url.scheme() == "http"
        && url.host_str() == Some(format!("{scheme}.localhost").as_str());
    if !custom_scheme && !windows_scheme {
        return None;
    }
    let mut segments = url.path().trim_start_matches('/').splitn(2, '/');
    if segments.next()? != token {
        return None;
    }
    let requested = segments.next()?;
    percent_decode_str(requested).decode_utf8().ok().map(|path| path.into_owned())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn serve_workspace_file(
    routes: &Arc<Mutex<HashMap<String, PageSource>>>,
    encoded_path: &str,
) -> Response<Cow<'static, [u8]>> {
    let denied = || {
        Response::builder()
            .status(404)
            .header(CACHE_CONTROL, "no-store")
            .body(Cow::Borrowed(&[][..]))
            .unwrap()
    };
    let Ok(path) = percent_decode_str(encoded_path.trim_start_matches('/')).decode_utf8() else {
        return denied();
    };
    let mut segments = path.splitn(2, '/');
    let Some(token) = segments.next().filter(|token| !token.is_empty()) else {
        return denied();
    };
    let Some(requested) = segments.next().filter(|path| !path.is_empty()) else {
        return denied();
    };
    let Some(source) = routes.lock().ok().and_then(|routes| routes.get(token).cloned()) else {
        return denied();
    };
    let Some(path) = web_preview_file(&source.root, &source.entry, requested) else {
        return denied();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return denied();
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream().to_string();
    let mut response = Response::builder()
        .status(200)
        .header(CACHE_CONTROL, "no-store")
        .header(CONTENT_TYPE, mime);
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm"))
    {
        response = response.header(CONTENT_SECURITY_POLICY, LOCAL_HTML_POLICY);
    }
    response.body(Cow::Owned(bytes)).unwrap_or_else(|_| denied())
}

#[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn navigation_is_limited_to_web_and_the_current_local_preview_route() {
        let token = "0123456789abcdef";
        assert!(allowed_navigation("https://example.test/page", "alera-preview-primary", token));
        assert!(allowed_navigation("http://example.test/page", "alera-preview-primary", token));
        assert!(allowed_navigation(
            "alera-preview-primary://localhost/0123456789abcdef/index.html",
            "alera-preview-primary",
            token,
        ));
        assert!(allowed_navigation(
            "http://alera-preview-primary.localhost/0123456789abcdef/index.html",
            "alera-preview-primary",
            token,
        ));
        for blocked in [
            "file:///C:/secret.txt",
            "javascript:alert(1)",
            "data:text/html,hello",
            "mailto:user@example.test",
            "https://user:secret@example.test/page",
            "alera-preview-secondary://localhost/0123456789abcdef/index.html",
            "alera-preview-primary://localhost/other/index.html",
        ] {
            assert!(!allowed_navigation(blocked, "alera-preview-primary", token), "{blocked}");
        }
        assert_eq!(
            local_preview_request(
                "alera-preview-primary://localhost/0123456789abcdef/site/index.html",
                PaneSlot::Primary,
                token,
            )
            .as_deref(),
            Some("site/index.html")
        );
        assert!(local_preview_request("https://example.test/page", PaneSlot::Primary, token).is_none());
        assert!(local_preview_request(
            "alera-preview-primary://localhost/other/index.html",
            PaneSlot::Primary,
            token,
        )
        .is_none());
    }

    #[test]
    fn reload_retries_workspace_file_reads_after_a_failure() {
        let directory = tempfile::tempdir().unwrap();
        let routes = Arc::new(Mutex::new(HashMap::from([(
            "token".to_owned(),
            PageSource {
                root: directory.path().to_path_buf(),
                entry: "index.html".to_owned(),
            },
        )])));
        let first = serve_workspace_file(&routes, "/token/index.html");
        assert_eq!(first.status(), 404);
        assert_eq!(first.headers().get(CACHE_CONTROL).unwrap(), "no-store");

        std::fs::write(directory.path().join("index.html"), "<h1>ready</h1>").unwrap();
        let second = serve_workspace_file(&routes, "/token/index.html");
        assert_eq!(second.status(), 200);
        assert_eq!(second.headers().get(CACHE_CONTROL).unwrap(), "no-store");
        let policy = second
            .headers()
            .get(CONTENT_SECURITY_POLICY)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(policy.contains("script-src 'self' 'unsafe-inline' http: https:"));
        assert!(policy.contains("style-src 'self' 'unsafe-inline' http: https:"));
        assert!(policy.contains("object-src 'none'"));
        assert!(policy.contains("base-uri 'self'"));

        std::fs::write(directory.path().join("styles.css"), "body { color: red; }").unwrap();
        let stylesheet = serve_workspace_file(&routes, "/token/styles.css");
        assert_eq!(stylesheet.status(), 200);
        assert!(stylesheet.headers().get(CONTENT_SECURITY_POLICY).is_none());
    }

    #[test]
    fn local_entry_urls_escape_each_workspace_path_segment() {
        assert_eq!(
            preview_protocol_url(PaneSlot::Primary, "abc", "site/中 文.html"),
            "alera-preview-primary://localhost/abc/site/%E4%B8%AD%20%E6%96%87%2Ehtml"
        );
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod unsupported {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Target {
        pub id: String,
        pub root: PathBuf,
        pub page: WebPreviewTarget,
    }

    #[derive(Default)]
    pub(crate) struct NativeWebPreview {
        page_load_subscribers: std::sync::Arc<
            std::sync::Mutex<Vec<async_channel::Sender<String>>>,
        >,
    }
    pub(crate) type SharedNativeWebPreview = Rc<RefCell<NativeWebPreview>>;

    impl NativeWebPreview {
        pub(crate) fn new(_: Option<PathBuf>) -> Self { Self::default() }
        pub(crate) fn subscribe_page_loads(&self) -> async_channel::Receiver<String> {
            let (sender, receiver) = async_channel::unbounded();
            if let Ok(mut subscribers) = self.page_load_subscribers.lock() {
                subscribers.push(sender);
            }
            receiver
        }
        pub(crate) fn prepare(&mut self, _: Option<Target>, _: Option<Target>, _: bool) {}
        pub(crate) fn place(&mut self, _: PaneSlot, _: &Target, _: Bounds<Pixels>, _: &mut Window) {}
        pub(crate) fn go_back(&self, _: PaneSlot) {}
        pub(crate) fn go_forward(&self, _: PaneSlot) {}
        pub(crate) fn retry(&mut self, _: PaneSlot) {}
        pub(crate) fn request_focus(&mut self, _: PaneSlot, _: &str) {}
        pub(crate) fn reload_for_saved_path(&self, _: &Path) {}
        pub(crate) fn current_address(&self, _: PaneSlot) -> Option<String> { None }
        pub(crate) fn current_default_browser_url(&self, _: PaneSlot) -> Option<String> { None }
        pub(crate) fn error(&self, _: PaneSlot) -> Option<&str> { Some("System web previews are not available on Linux; use the default browser") }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(super) use unsupported::{NativeWebPreview, SharedNativeWebPreview, Target};
