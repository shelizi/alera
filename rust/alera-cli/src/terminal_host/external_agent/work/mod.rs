//! `work_list`, `work_claim`, `work_progress`, `work_ask`, `work_report`, and
//! what a claim gives access to.

use alera_core::runtime::RuntimeStore;
use serde_json::{Map, Value};

use super::{CallContext, Claim, ClaimCheck, ErrorCode, ExternalFuture, ExternalToolHandler};

pub(super) struct WorkTools {
    pub(super) store: RuntimeStore,
}

impl ExternalToolHandler for WorkTools {
    fn tools(&self) -> &'static [&'static str] {
        &[
            "work_list",
            "work_claim",
            "work_progress",
            "work_ask",
            "work_report",
        ]
    }

    fn call<'a>(
        &'a self,
        _context: &'a CallContext,
        _tool: &'a str,
        _arguments: &'a Map<String, Value>,
    ) -> ExternalFuture<'a, Value> {
        Box::pin(async { Err(ErrorCode::Internal.into()) })
    }
}

impl ClaimCheck for WorkTools {
    fn claim<'a>(
        &'a self,
        _context: &'a CallContext,
        _claim_id: &'a str,
    ) -> ExternalFuture<'a, Claim> {
        Box::pin(async { Err(ErrorCode::ClaimInvalid.into()) })
    }
}
