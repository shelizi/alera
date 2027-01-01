//! The last check before a change lands. It may have been revoked after it
//! started, while its content was still being prepared.

use std::cell::Cell;

use super::super::ErrorCode;

pub(super) struct Gate {
    check: Box<dyn Fn() -> Result<(), ErrorCode> + Send>,
    refused: Cell<Option<ErrorCode>>,
}

impl Gate {
    pub(super) fn new(check: impl Fn() -> Result<(), ErrorCode> + Send + 'static) -> Self {
        Self {
            check: Box::new(check),
            refused: Cell::new(None),
        }
    }

    /// Whether the change may still be written. A refusal is kept.
    pub(super) fn open(&self) -> bool {
        if self.refused.get().is_none() {
            self.refused.set((self.check)().err());
        }
        self.refused.get().is_none()
    }

    /// Why [`Gate::open`] refused.
    pub(super) fn refusal(&self) -> ErrorCode {
        self.refused.get().unwrap_or(ErrorCode::Internal)
    }

    pub(super) fn was_refused(&self) -> bool {
        self.refused.get().is_some()
    }
}
