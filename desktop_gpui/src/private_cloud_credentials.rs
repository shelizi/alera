//! OS-managed secure input. No editable password field or its undo history
//! enters GPUI state. This prompt is only opened by an explicit user action.
//!
//! The Windows prompt runs a message loop of its own. It MUST NOT be opened
//! while GPUI holds its app state (a click handler, an `update`), because the
//! messages of that loop enter GPUI again and the process ends.
use super::Window;
use alera_gpui_desktop::native_i18n::{tr, tr_message, UiLocale};
use std::io;

pub(super) struct LocalCredentials {
    pub login: String,
    pub password: String,
}

impl Drop for LocalCredentials {
    fn drop(&mut self) {
        // Wipe our transient owned strings, not buffers owned by the OS or
        // authenticated Runtime transport.
        for value in [&mut self.login, &mut self.password] {
            unsafe {
                for byte in value.as_mut_vec() {
                    std::ptr::write_volatile(byte, 0);
                }
            }
        }
    }
}

/// The window that owns the prompt, taken while the window is at hand.
#[cfg(windows)]
pub(super) fn owner_of(window: &Window) -> io::Result<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window)
        .map_err(|_| io::Error::other("Native window unavailable"))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(io::Error::other("Native window unavailable"));
    };
    Ok(handle.hwnd.get())
}

#[cfg(not(windows))]
pub(super) fn owner_of(_window: &Window) -> io::Result<isize> {
    Err(io::Error::other(
        "Native credential dialog unavailable on this platform",
    ))
}

#[cfg(windows)]
pub(super) fn prompt(locale: UiLocale, owner: isize, origin: &str) -> io::Result<Option<LocalCredentials>> {
    use std::{ffi::c_void, ptr::null_mut};

    #[repr(C)]
    struct CredUiInfo {
        size: u32,
        parent: *mut c_void,
        message: *const u16,
        caption: *const u16,
        banner: *mut c_void,
    }
    #[link(name = "credui")]
    extern "system" {
        fn CredUIPromptForCredentialsW(
            info: *const CredUiInfo,
            target: *const u16,
            reserved: *mut c_void,
            auth_error: u32,
            user: *mut u16,
            user_chars: u32,
            password: *mut u16,
            password_chars: u32,
            save: *mut i32,
            flags: u32,
        ) -> u32;
    }

    struct Buffer<const N: usize>([u16; N]);
    impl<const N: usize> Drop for Buffer<N> {
        fn drop(&mut self) {
            for unit in &mut self.0 {
                unsafe { std::ptr::write_volatile(unit, 0) }
            }
        }
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn decode(buffer: &[u16]) -> io::Result<String> {
        let end = buffer
            .iter()
            .position(|unit| *unit == 0)
            .ok_or_else(|| io::Error::other("Credential input is too long"))?;
        String::from_utf16(&buffer[..end]).map_err(|_| io::Error::other("Invalid credential input"))
    }

    if origin.is_empty() || origin.len() > 2048 || origin.chars().any(char::is_control) {
        return Err(io::Error::other("Invalid private server origin"));
    }
    let caption = wide(&tr(locale, "Alera private cloud sign-in"));
    let message = wide(&tr_message(locale, &format!(
        "Sign in with the local account created by your server administrator.\nServer: {origin}"
    )));
    let target = wide(&format!("Alera private cloud {origin}"));
    let info = CredUiInfo {
        size: std::mem::size_of::<CredUiInfo>() as u32,
        parent: owner as *mut c_void,
        message: message.as_ptr(),
        caption: caption.as_ptr(),
        banner: null_mut(),
    };
    let mut user = Buffer([0u16; 514]);
    let mut password = Buffer([0u16; 257]);
    let mut save = 0i32;
    const DO_NOT_PERSIST: u32 = 0x0000_0002;
    const EXCLUDE_CERTIFICATES: u32 = 0x0000_0008;
    const ALWAYS_SHOW_UI: u32 = 0x0000_0080;
    const GENERIC_CREDENTIALS: u32 = 0x0004_0000;
    const ERROR_CANCELLED: u32 = 1223;
    let result = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            target.as_ptr(),
            null_mut(),
            0,
            user.0.as_mut_ptr(),
            user.0.len() as u32,
            password.0.as_mut_ptr(),
            password.0.len() as u32,
            &mut save,
            DO_NOT_PERSIST | EXCLUDE_CERTIFICATES | ALWAYS_SHOW_UI | GENERIC_CREDENTIALS,
        )
    };
    if result == ERROR_CANCELLED {
        return Ok(None);
    }
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    let credentials = LocalCredentials {
        login: decode(&user.0)?,
        password: decode(&password.0)?,
    };
    if credentials.login.is_empty()
        || credentials.login.len() > 320
        || credentials.password.is_empty()
        || credentials.password.len() > 1024
    {
        return Err(io::Error::other("Invalid local sign-in input"));
    }
    Ok(Some(credentials))
}

#[cfg(not(windows))]
pub(super) fn prompt(_locale: UiLocale, _owner: isize, _origin: &str) -> io::Result<Option<LocalCredentials>> {
    Err(io::Error::other(
        "Native credential dialog unavailable on this platform",
    ))
}
