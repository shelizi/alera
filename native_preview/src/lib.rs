//! Opt-in, read-only native document previews shared by desktop frontends.
//! A failed probe or activation is never an instruction to launch a process:
//! the caller retains ownership of its existing platform open flow.

use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    UnsupportedPlatform,
    InvalidSource,
    UntrustedSource,
    MissingHandler,
    InvalidViewport,
    ActivationFailed,
    WorkerTimeout,
    WorkerExited,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenRoute {
    ExistingInternalEditor,
    NativePreview,
    ExistingPlatformFallback,
}

/// Existing supported editors retain priority, even when Windows has also
/// registered a preview handler. All native failures use the old fallback.
pub fn open_route(
    existing_internal_editor: bool,
    native_probe: impl FnOnce() -> Result<(), Unavailable>,
) -> OpenRoute {
    if existing_internal_editor {
        OpenRoute::ExistingInternalEditor
    } else if native_probe().is_ok() {
        OpenRoute::NativePreview
    } else {
        OpenRoute::ExistingPlatformFallback
    }
}

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::PreviewSession;
#[cfg(windows)]
mod classic_bridge;
#[cfg(windows)]
mod anchor;
#[cfg(windows)]
mod worker;
#[cfg(windows)]
mod worker_main;
#[cfg(windows)]
pub use anchor::PreviewAnchor;
#[cfg(windows)]
pub use worker::{PreviewRequest, PreviewSize, PreviewWorker, WorkerStatus, DEFAULT_OPEN_TIMEOUT, WORKER_FLAG};
#[cfg(windows)]
pub use worker_main::dispatch_worker;

/// Detect a registered handler without activating COM or launching Office.
/// The result is only a capability hint; actual rendering can still fail.
pub fn probe(root: &Path, path: &Path) -> Result<(), Unavailable> {
    #[cfg(windows)]
    {
        win::resolve(root, path).map(|_| ())
    }
    #[cfg(not(windows))]
    {
        let _ = (root, path);
        Err(Unavailable::UnsupportedPlatform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_text_editor_wins_without_probing() {
        assert_eq!(
            open_route(true, || panic!("must not probe for a supported editor")),
            OpenRoute::ExistingInternalEditor
        );
    }

    #[test]
    fn registered_preview_is_opt_in_for_unsupported_file() {
        assert_eq!(open_route(false, || Ok(())), OpenRoute::NativePreview);
    }

    #[test]
    fn all_native_failures_return_existing_fallback() {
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
            assert_eq!(
                open_route(false, || Err(reason)),
                OpenRoute::ExistingPlatformFallback
            );
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_uses_original_platform_fallback() {
        assert_eq!(
            probe(Path::new("."), Path::new("report.xlsx")),
            Err(Unavailable::UnsupportedPlatform)
        );
    }
}
