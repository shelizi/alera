use crate::Unavailable;
use std::{
    fs,
    marker::PhantomData,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, PathBuf, Prefix},
    rc::Rc,
};
use windows::{
    core::{implement, w, IUnknown, Interface, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{E_NOTIMPL, HWND, RECT},
        Storage::FileSystem::GetDriveTypeW,
        System::{
            Com::{
                CLSIDFromString, CoCreateInstance, CoInitializeEx, CoUninitialize, IStream,
                CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, STGM_READ,
                STGM_SHARE_DENY_NONE,
            },
            Ole::IObjectWithSite,
        },
        UI::{
            Shell::{
                AssocIsDangerous, AssocQueryStringW, IInitializeWithItem, IPreviewHandler,
                IPreviewHandlerFrame, IPreviewHandlerFrame_Impl, IShellItem,
                PropertiesSystem::{IInitializeWithFile, IInitializeWithStream},
                SHCreateItemFromParsingName, SHCreateStreamOnFileEx, ASSOCF_NONE,
                ASSOCSTR_SHELLEXTENSION, PREVIEWHANDLERFRAMEINFO,
            },
            WindowsAndMessaging::{IsWindow, MSG},
        },
    },
};

fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn contains_protected_component(path: &Path) -> bool {
    path.components().any(|component| match component {
        Component::Normal(name) => name.to_str().is_some_and(|name|
            [".git", ".hg", ".svn"].iter().any(|protected| name.eq_ignore_ascii_case(protected))),
        _ => false,
    })
}

pub(crate) fn trusted_source(root: &Path, path: &Path) -> Result<PathBuf, Unavailable> {
    // Office bypasses the text reader, not its workspace path protections.
    // Check the requested relative path before resolving aliases, and check
    // the canonical workspace-relative path again after resolution.
    if !path.is_absolute() {
        if path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err(Unavailable::InvalidSource);
        }
        if contains_protected_component(path) {
            return Err(Unavailable::UntrustedSource);
        }
    }
    let root = dunce::canonicalize(root).map_err(|_| Unavailable::InvalidSource)?;
    if path.strip_prefix(&root).is_ok_and(contains_protected_component) {
        return Err(Unavailable::UntrustedSource);
    }
    let path = dunce::canonicalize(root.join(path)).map_err(|_| Unavailable::InvalidSource)?;
    let relative = path.strip_prefix(&root).map_err(|_| Unavailable::InvalidSource)?;
    if contains_protected_component(relative) {
        return Err(Unavailable::UntrustedSource);
    }
    if !path.is_file() {
        return Err(Unavailable::InvalidSource);
    }
    // Reject network/device paths. This conservative first version supports
    // fixed local drives only, and never strips a Mark of the Web.
    let drive = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return Err(Unavailable::UntrustedSource),
        },
        _ => return Err(Unavailable::UntrustedSource),
    };
    let volume = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // DRIVE_FIXED = 3.
    if unsafe { GetDriveTypeW(PCWSTR(volume.as_ptr())) } != 3 {
        return Err(Unavailable::UntrustedSource);
    }
    if path
        .file_name()
        .is_none_or(|name| name.encode_wide().any(|ch| ch == b':' as u16))
    {
        return Err(Unavailable::UntrustedSource);
    }
    let mut zone = path.as_os_str().to_os_string();
    zone.push(":Zone.Identifier");
    match fs::File::open(PathBuf::from(zone)) {
        Ok(_) => return Err(Unavailable::UntrustedSource),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err(Unavailable::UntrustedSource),
    }
    Ok(path)
}

pub(crate) fn resolve(root: &Path, path: &Path) -> Result<(PathBuf, GUID), Unavailable> {
    let path = trusted_source(root, path)?;
    let extension = path.extension().ok_or(Unavailable::MissingHandler)?;
    let mut assoc = std::ffi::OsString::from(".");
    assoc.push(extension);
    let assoc = wide(&assoc);
    if unsafe { AssocIsDangerous(PCWSTR(assoc.as_ptr())).as_bool() } {
        return Err(Unavailable::UntrustedSource);
    }
    // Ask the OS association resolver; no Office-specific CLSIDs or ProgIDs.
    let mut clsid = [0u16; 64];
    let mut len = clsid.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_SHELLEXTENSION,
            PCWSTR(assoc.as_ptr()),
            w!("{8895b1c6-b41f-4c1c-a562-0d564250836f}"),
            Some(PWSTR(clsid.as_mut_ptr())),
            &mut len,
        )
    };
    if hr.is_err() || len != 39 || clsid[0] != b'{' as u16 || clsid[37] != b'}' as u16 {
        return Err(Unavailable::MissingHandler);
    }
    let clsid = unsafe { CLSIDFromString(PCWSTR(clsid.as_ptr())) }
        .map_err(|_| Unavailable::MissingHandler)?;
    Ok((path, clsid))
}

// Keep the COM apartment alive until the handler and all its interfaces are
// released. The Rc marker prevents moving a session across apartments.
struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn init() -> Result<Self, Unavailable> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .map_err(|_| Unavailable::ActivationFailed)?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[implement(IPreviewHandlerFrame)]
struct PreviewFrame;

impl IPreviewHandlerFrame_Impl for PreviewFrame_Impl {
    fn GetWindowContext(&self) -> windows::core::Result<PREVIEWHANDLERFRAMEINFO> {
        // This backend does not forward keyboard commands into the host.
        Ok(PREVIEWHANDLERFRAMEINFO::default())
    }

    fn TranslateAccelerator(&self, _: *const MSG) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

/// Owns a single live preview on the caller's dedicated, pumping STA thread.
/// Never activate or resize on the main editor/terminal event loop.
pub struct PreviewSession {
    handler: IPreviewHandler,
    site: Option<IObjectWithSite>,
    _frame: Option<IPreviewHandlerFrame>,
    _stream: Option<IStream>,
    parent: HWND,
    initialized: bool,
    _apartment: Apartment,
}

impl PreviewSession {
    /// # Safety
    /// The caller must own a dedicated preview HWND and keep it alive until
    /// this session is dropped, pump its STA messages, supply physical-pixel
    /// client coordinates, and hide/destroy the host when its pane is hidden.
    /// COM calls may block; use an isolated worker process in production.
    pub unsafe fn open(
        root: &Path,
        path: &Path,
        parent: HWND,
        rect: RECT,
    ) -> Result<Self, Unavailable> {
        Self::open_reporting_size(root, path, parent, rect, |_| {})
    }

    /// Report the trusted local file size before starting Office COM work.
    /// This callback runs only in the dedicated preview worker.
    pub(crate) unsafe fn open_reporting_size(
        root: &Path,
        path: &Path,
        parent: HWND,
        rect: RECT,
        report_size: impl FnOnce(u64),
    ) -> Result<Self, Unavailable> {
        if !IsWindow(Some(parent)).as_bool() || !valid_rect(rect) {
            return Err(Unavailable::InvalidViewport);
        }
        let (path, clsid) = resolve(root, path)?;
        let metadata = fs::metadata(&path).map_err(|_| Unavailable::InvalidSource)?;
        if !metadata.is_file() { return Err(Unavailable::InvalidSource); }
        report_size(metadata.len());
        let apartment = Apartment::init()?;
        // Out-of-process only. Never load a handler into the editor process
        // or alter the handler's installed security settings.
        let handler: IPreviewHandler =
            CoCreateInstance(&clsid, None::<&IUnknown>, CLSCTX_LOCAL_SERVER)
                .map_err(|_| Unavailable::ActivationFailed)?;
        let mut session = Self {
            handler,
            site: None,
            _frame: None,
            _stream: None,
            parent,
            initialized: false,
            _apartment: apartment,
        };
        let source = wide(path.as_os_str());
        let mode = STGM_READ.0;
        // Only fall back to another initialization interface when the
        // preceding interface is absent, not when it refused the document.
        if let Ok(init) = session.handler.cast::<IInitializeWithStream>() {
            let stream = SHCreateStreamOnFileEx(
                PCWSTR(source.as_ptr()),
                mode | STGM_SHARE_DENY_NONE.0,
                0,
                false,
                None::<&IStream>,
            )
            .map_err(|_| Unavailable::ActivationFailed)?;
            init.Initialize(&stream, mode)
                .map_err(|_| Unavailable::ActivationFailed)?;
            session._stream = Some(stream);
        } else if let Ok(init) = session.handler.cast::<IInitializeWithItem>() {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(source.as_ptr()), None)
                .map_err(|_| Unavailable::ActivationFailed)?;
            init.Initialize(&item, mode)
                .map_err(|_| Unavailable::ActivationFailed)?;
        } else if let Ok(init) = session.handler.cast::<IInitializeWithFile>() {
            init.Initialize(PCWSTR(source.as_ptr()), mode)
                .map_err(|_| Unavailable::ActivationFailed)?;
        } else {
            return Err(Unavailable::ActivationFailed);
        }
        session.initialized = true;
        if let Ok(site) = session.handler.cast::<IObjectWithSite>() {
            let frame: IPreviewHandlerFrame = PreviewFrame.into();
            site.SetSite(&frame)
                .map_err(|_| Unavailable::ActivationFailed)?;
            session.site = Some(site);
            session._frame = Some(frame);
        }
        session
            .handler
            .SetWindow(parent, &rect)
            .map_err(|_| Unavailable::ActivationFailed)?;
        session
            .handler
            .DoPreview()
            .map_err(|_| Unavailable::ActivationFailed)?;
        Ok(session)
    }

    /// Resize the same preview; no reinitialization or document reload.
    pub fn resize(&self, rect: RECT) -> Result<(), Unavailable> {
        if !valid_rect(rect) || !unsafe { IsWindow(Some(self.parent)).as_bool() } {
            return Err(Unavailable::InvalidViewport);
        }
        unsafe { self.handler.SetRect(&rect) }.map_err(|_| Unavailable::ActivationFailed)
    }
}

fn valid_rect(rect: RECT) -> bool {
    rect.left >= 0 && rect.top >= 0 && rect.right > rect.left && rect.bottom > rect.top
}

impl Drop for PreviewSession {
    fn drop(&mut self) {
        unsafe {
            if self.initialized {
                let _ = self.handler.Unload();
            }
            if let Some(site) = &self.site {
                let _ = site.SetSite(None::<&IUnknown>);
            }
        }
        // Fields release the COM interfaces before the final Apartment field.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_viewport_rejected() {
        assert!(!valid_rect(RECT::default()));
        assert!(valid_rect(RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 480
        }));
    }

    #[test]
    fn protected_and_parent_paths_never_reach_the_handler() {
        for path in [".git/report.docx", "folder/.HG/report.docx", ".svn/report.docx"] {
            assert_eq!(resolve(Path::new("."), Path::new(path)).unwrap_err(),
                Unavailable::UntrustedSource);
        }
        assert_eq!(resolve(Path::new("."), Path::new("folder/../report.docx")).unwrap_err(),
            Unavailable::InvalidSource);
    }

    #[test]
    fn actual_missing_file_is_not_previewable() {
        assert_eq!(
            resolve(
                Path::new("."),
                Path::new("missing-alera-preview-fixture.docx")
            )
            .unwrap_err(),
            Unavailable::InvalidSource
        );
    }
}
