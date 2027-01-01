//! `list_files`, `read_file`, `search_text`, `apply_patch`, `diff`, `commit`.

use std::sync::Arc;

use serde_json::{Map, Value};

use super::{CallContext, ClaimCheck, ErrorCode, ExternalFuture, ExternalToolHandler};

pub(super) struct FileTools {
    pub(super) claims: Arc<dyn ClaimCheck>,
}

impl ExternalToolHandler for FileTools {
    fn tools(&self) -> &'static [&'static str] {
        &[
            "list_files",
            "read_file",
            "search_text",
            "apply_patch",
            "diff",
            "commit",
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
