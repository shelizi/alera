//! Every request of the Host in one table: its name, how it is routed, whether
//! a phone may send it and what a phone looks for before it does.
//!
//! A new request needs one row here and its handler. What is not in the table
//! runs only for local clients, and a phone is refused.
use super::request_route_policy::{
    mobile_conflicting_deferred_operation, mobile_deferred_operation, MobileDeferredRoute,
    MobileWorkspaceFileOperation, RequestRoutePolicy,
};
use alera_core::runtime::ManagementMobileAccess;
use std::collections::HashMap;
use std::sync::LazyLock;

mod management;
mod shared;
mod workspace_files;
mod workspace_git;

const SECTIONS: [&[Request]; 4] = [
    management::REQUESTS,
    shared::REQUESTS,
    workspace_files::REQUESTS,
    workspace_git::REQUESTS,
];

pub(super) const MANAGEMENT_PREFIX: &str = "mobile.management.";

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub(super) name: &'static str,
    /// Also says whether a phone may send it at all.
    pub(super) policy: RequestRoutePolicy,
    /// The first capability a phone looks for before it sends this. None when
    /// every Host has the request, or when only local clients send it. The
    /// lists that announce capabilities stay as they are and in their order.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) capability: Option<&'static str>,
    pub(super) management: Option<ManagementRequest>,
}

/// What a phone has to send with a request of the management Agents, and the
/// access the user must have given it.
#[derive(Clone, Copy)]
pub(super) struct ManagementRequest {
    pub(super) level: ManagementLevel,
    /// No other field is accepted.
    pub(super) fields: &'static [&'static str],
    pub(super) names_session: bool,
    pub(super) names_generation: bool,
}

#[derive(Clone, Copy)]
pub(super) enum ManagementLevel {
    /// Tells a phone also that it has no access.
    Always,
    Read,
    Control,
    Review,
}

impl ManagementLevel {
    pub(super) fn permits(self, mode: ManagementMobileAccess) -> bool {
        use ManagementMobileAccess as Mode;
        match self {
            Self::Always => true,
            Self::Read => mode != Mode::Disabled,
            Self::Control => matches!(mode, Mode::Control | Mode::Review),
            Self::Review => mode == Mode::Review,
        }
    }
}

impl Request {
    const fn needs(mut self, capability: &'static str) -> Self {
        self.capability = Some(capability);
        self
    }

    /// It has to name the conversation.
    const fn of_session(self) -> Self {
        self.with_scope(false)
    }

    /// It has to name the conversation and its running generation.
    const fn of_generation(self) -> Self {
        self.with_scope(true)
    }

    const fn with_scope(self, names_generation: bool) -> Self {
        let Some(management) = self.management else {
            panic!("only a management request names a conversation");
        };
        Self {
            management: Some(ManagementRequest {
                names_session: true,
                names_generation,
                ..management
            }),
            ..self
        }
    }
}

const fn request(name: &'static str, policy: RequestRoutePolicy) -> Request {
    Request {
        name,
        policy,
        capability: None,
        management: None,
    }
}

const fn management(
    name: &'static str,
    policy: RequestRoutePolicy,
    level: ManagementLevel,
    fields: &'static [&'static str],
) -> Request {
    Request {
        management: Some(ManagementRequest {
            level,
            fields,
            names_session: false,
            names_generation: false,
        }),
        ..request(name, policy)
    }
}

const fn file_operation(
    name: &'static str,
    operation: MobileWorkspaceFileOperation,
    capability: &'static str,
) -> Request {
    let route = MobileDeferredRoute::WorkspaceFile(operation);
    request(name, mobile_deferred_operation(route)).needs(capability)
}

/// Waits its turn among the changes of the runtime.
const fn conflicting_file_operation(
    name: &'static str,
    operation: MobileWorkspaceFileOperation,
    capability: &'static str,
) -> Request {
    let route = MobileDeferredRoute::WorkspaceFile(operation);
    request(name, mobile_conflicting_deferred_operation(route)).needs(capability)
}

/// Asked several times for each request, so names are not searched in a row.
static BY_NAME: LazyLock<HashMap<&'static str, &'static Request>> = LazyLock::new(|| {
    SECTIONS
        .into_iter()
        .flatten()
        .map(|request| (request.name, request))
        .collect()
});

pub(super) fn find_request(name: &str) -> Option<&'static Request> {
    BY_NAME.get(name).copied()
}

/// `method` comes without [`MANAGEMENT_PREFIX`].
pub(super) fn find_management_request(method: &str) -> Option<&'static ManagementRequest> {
    management::REQUESTS
        .iter()
        .find(|request| request.name.strip_prefix(MANAGEMENT_PREFIX) == Some(method))?
        .management
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::super::mobile_gateway_surface::MOBILE_HELLO_CAPABILITIES;
    use super::*;

    fn all() -> impl Iterator<Item = &'static Request> {
        SECTIONS.into_iter().flatten()
    }

    #[test]
    fn each_request_has_one_row() {
        let mut seen = std::collections::HashSet::new();
        for request in all() {
            assert!(
                seen.insert(request.name),
                "{} is listed twice",
                request.name
            );
        }
    }

    /// A phone hides what it finds no capability for, so a forgotten one makes
    /// a finished feature invisible.
    #[test]
    fn what_a_phone_looks_for_is_announced() {
        // Every Host answers these, or the phone tries them and falls back.
        const WITHOUT: [&str; 4] = [
            "mobile.status.get",
            "mobile.terminalModel.cancel",
            "mobile.terminalModel.get",
            "mobile.terminalModel.switch",
        ];
        // Announced only where the computer can do it.
        let sometimes = |capability: &str| {
            capability == "mobileWorkspaceMediaPreviewV1"
                || cfg!(not(any(windows, target_os = "linux")))
                    && [
                        "mobileWorkspaceDirectoryCopyV1",
                        "mobileWorkspaceDirectoryRelocateV1",
                        "mobileWorkspaceNativeTrashV1",
                        "mobileWorkspaceZipCreateV1",
                        "mobileWorkspaceZipV1",
                    ]
                    .contains(&capability)
        };
        for request in all() {
            let name = request.name;
            match request.capability {
                Some(capability) => {
                    assert!(request.policy.mobile_allowed, "{name}");
                    assert!(
                        MOBILE_HELLO_CAPABILITIES.contains(&capability) || sometimes(capability),
                        "{name} needs {capability}, which no phone is told"
                    );
                }
                None => assert!(
                    !name.starts_with("mobile.") || WITHOUT.contains(&name),
                    "{name} names no capability"
                ),
            }
        }
    }

    #[test]
    fn management_requests_are_complete() {
        for request in all() {
            let name = request.name;
            assert_eq!(
                request.management.is_some(),
                name.starts_with(MANAGEMENT_PREFIX),
                "{name}"
            );
            let Some(management) = &request.management else {
                continue;
            };
            assert!(request.policy.mobile_allowed, "{name}");
            let field = |field| management.fields.contains(&field);
            assert!(
                !management.names_session || field("managementSessionId"),
                "{name}"
            );
            assert!(
                !management.names_generation || field("generation"),
                "{name}"
            );
        }
    }
}
