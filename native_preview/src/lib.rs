//! Opt-in, read-only native document previews shared by desktop frontends.
//! A failed probe or activation is never an instruction to launch a process:
//! the caller retains ownership of its existing platform open flow.

use std::path::Path;

pub mod document_search;
#[cfg(windows)]
pub mod document_navigation;
#[cfg(windows)]
mod search_job;
#[cfg(windows)]
pub use search_job::{SearchJob, MAX_SEARCH_REPLY};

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

impl Unavailable {
    /// Stable negative codes for the Classic bridge; keep the v1 update
    /// return value compatible and report detailed failures separately.
    pub fn failure_code(self) -> i32 {
        match self {
            Self::UnsupportedPlatform => -2,
            Self::InvalidSource => -3,
            Self::UntrustedSource => -4,
            Self::MissingHandler => -5,
            Self::InvalidViewport => -6,
            Self::ActivationFailed => -7,
            Self::WorkerTimeout => -8,
            Self::WorkerExited => -9,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::UnsupportedPlatform => "Native document preview is not supported on this platform.",
            Self::InvalidSource => "The document is missing, unreadable, or outside the workspace.",
            Self::UntrustedSource => "Native preview is blocked for an untrusted, protected, or non-local document.",
            Self::MissingHandler => "No compatible native preview handler is installed.",
            Self::InvalidViewport => "The document preview window is unavailable.",
            Self::ActivationFailed => "The installed preview handler could not open this document.",
            Self::WorkerTimeout => "The document preview timed out. The document may be complex or Office may be busy.",
            Self::WorkerExited => "The document preview process stopped unexpectedly.",
        }
    }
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
mod host_window;
#[cfg(windows)]
mod worker;
#[cfg(windows)]
mod worker_main;
#[cfg(windows)]
pub use anchor::PreviewAnchor;
#[cfg(windows)]
pub use host_window::{
    clip_native_children, release_composition_request, request_windowed_composition,
    DISABLE_DIRECT_COMPOSITION,
};
#[cfg(windows)]
pub use worker::{document_open_timeout, PreviewRequest, PreviewSize, PreviewWorker, WorkerStatus, DEFAULT_OPEN_TIMEOUT, WORKER_FLAG};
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
