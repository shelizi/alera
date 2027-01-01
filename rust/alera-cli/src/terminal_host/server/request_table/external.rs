//! External Agents on this computer: access, grants and audit. Only a local
//! client may open or widen anything. A phone reads and turns off.
use super::super::request_route_policy::{LOCAL, LOCAL_CONFLICT, MOBILE, MOBILE_CONFLICT};
use super::ManagementLevel::*;
use super::{management, request, Request};

pub(super) const REQUESTS: &[Request] = &[
    request("external.access", LOCAL),
    request("external.audit", LOCAL),
    request("external.commands", LOCAL)
        .desktop_fields(&["assignmentId"])
        .desktop_name("externalCommands"),
    request("external.confirmGrant", LOCAL_CONFLICT),
    request("external.revokeAgent", LOCAL_CONFLICT),
    request("external.revokeGrant", LOCAL_CONFLICT),
    request("external.setAccess", LOCAL_CONFLICT),
    request("external.stopCommand", LOCAL)
        .desktop_fields(&["commandId"])
        .desktop_name("stopExternalCommand"),
    request("external.updateAgent", LOCAL_CONFLICT),
    management(
        "mobile.management.disableExternalAccess",
        MOBILE_CONFLICT,
        Control,
        &["agentId"],
    )
    .needs("externalAgentsV1"),
    management("mobile.management.externalAccess", MOBILE, Read, &[]).needs("externalAgentsV1"),
];
