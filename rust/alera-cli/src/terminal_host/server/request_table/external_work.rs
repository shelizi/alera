//! Work of external Agents.
use super::super::request_route_policy::LOCAL;
use super::{request, Request};

pub(super) const REQUESTS: &[Request] = &[request("external.dispatchNow", LOCAL)
    .desktop_fields(&["assignmentId"])
    .desktop_name("dispatchExternalNow")];
