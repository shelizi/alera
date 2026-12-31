//! Every request of the Host in one table: its name, how it is routed, whether
//! a phone may send it and what a phone looks for before it does. It also says
//! what the GPUI app may send through `native-management-bridge`.
//!
//! A new request needs one row here and its handler. What is not in the table
//! runs only for local clients, and a phone and that relay refuse it.
use super::request_route_policy::{
    mobile_conflicting_deferred_operation, mobile_deferred_operation, MobileDeferredRoute,
    MobileWorkspaceFileOperation, RequestRoutePolicy, LOCAL,
};
use alera_core::runtime::ManagementMobileAccess;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

mod desktop;
mod management;
mod shared;
mod workspace_files;
mod workspace_git;

const SECTIONS: [&[Request]; 5] = [
    desktop::REQUESTS,
    management::REQUESTS,
    shared::REQUESTS,
    workspace_files::REQUESTS,
    workspace_git::REQUESTS,
];

pub(super) const MANAGEMENT_PREFIX: &str = "mobile.management.";
const DESKTOP_PREFIX: &str = "managementAgent.";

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
    /// None when the relay of the GPUI app refuses it.
    desktop: Option<DesktopRow>,
}

/// What a row says about the GPUI app.
#[derive(Clone, Copy)]
struct DesktopRow {
    /// Only where the app has a name of its own for it.
    name: Option<&'static str>,
    /// None when a phone sends the same and the row has its fields already.
    fields: Option<&'static [&'static str]>,
    /// Fields of a phone that are refused here.
    without: &'static [&'static str],
    names_session: bool,
    wait: DesktopWait,
}

/// How long the relay waits for an answer before the outcome is unknown.
#[derive(Clone, Copy)]
pub(super) enum DesktopWait {
    Short,
    Usual,
    Long,
    Usage,
    /// Runs the action the user decided about.
    Decision,
}

impl DesktopWait {
    const fn duration(self) -> Duration {
        Duration::from_secs(match self {
            Self::Short => 10,
            Self::Usual => 15,
            Self::Long => 60,
            Self::Usage => 90,
            Self::Decision => 180,
        })
    }
}

/// What the relay of the GPUI app needs to know about one request.
pub(crate) struct DesktopRequest {
    /// The name the Host knows it by.
    pub(crate) host_name: String,
    fields: &'static [&'static str],
    without: &'static [&'static str],
    pub(crate) names_session: bool,
    pub(crate) names_generation: bool,
    pub(crate) wait: Duration,
}

impl DesktopRequest {
    pub(crate) fn accepts(&self, field: &str) -> bool {
        self.fields.contains(&field) && !self.without.contains(&field)
    }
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

    /// The GPUI app sends it as a phone does.
    const fn on_desktop(self) -> Self {
        assert!(self.management.is_some(), "the row has no fields to share");
        self.with_desktop(None)
    }

    /// The GPUI app sends it with these fields.
    const fn desktop_fields(self, fields: &'static [&'static str]) -> Self {
        self.with_desktop(Some(fields))
    }

    const fn with_desktop(self, fields: Option<&'static [&'static str]>) -> Self {
        Self {
            desktop: Some(DesktopRow {
                name: None,
                fields,
                without: &[],
                names_session: false,
                wait: DesktopWait::Usual,
            }),
            ..self
        }
    }

    const fn desktop_row(self) -> DesktopRow {
        match self.desktop {
            Some(row) => row,
            None => panic!("the GPUI app does not send this"),
        }
    }

    const fn desktop_name(self, name: &'static str) -> Self {
        Self {
            desktop: Some(DesktopRow {
                name: Some(name),
                ..self.desktop_row()
            }),
            ..self
        }
    }

    const fn desktop_without(self, without: &'static [&'static str]) -> Self {
        Self {
            desktop: Some(DesktopRow {
                without,
                ..self.desktop_row()
            }),
            ..self
        }
    }

    /// It has to name the conversation.
    const fn desktop_of_session(self) -> Self {
        Self {
            desktop: Some(DesktopRow {
                names_session: true,
                ..self.desktop_row()
            }),
            ..self
        }
    }

    const fn desktop_waits(self, wait: DesktopWait) -> Self {
        Self {
            desktop: Some(DesktopRow {
                wait,
                ..self.desktop_row()
            }),
            ..self
        }
    }

    /// The name the GPUI app uses and what its relay checks.
    fn for_desktop(&self) -> Option<(&'static str, DesktopRequest)> {
        let row = self.desktop?;
        let shared = self.name.strip_prefix(MANAGEMENT_PREFIX);
        let name = row
            .name
            .or(shared)
            .or_else(|| self.name.strip_prefix(DESKTOP_PREFIX))?;
        let phone = self.management;
        Some((
            name,
            DesktopRequest {
                host_name: match shared {
                    Some(method) => format!("{DESKTOP_PREFIX}{method}"),
                    None => self.name.to_owned(),
                },
                fields: row.fields.or(phone.map(|phone| phone.fields))?,
                without: row.without,
                names_session: row.names_session || phone.is_some_and(|phone| phone.names_session),
                names_generation: phone.is_some_and(|phone| phone.names_generation),
                wait: row.wait.duration(),
            },
        ))
    }
}

const fn request(name: &'static str, policy: RequestRoutePolicy) -> Request {
    Request {
        name,
        policy,
        capability: None,
        management: None,
        desktop: None,
    }
}

/// Only the GPUI app sends it.
const fn desktop(name: &'static str, fields: &'static [&'static str]) -> Request {
    request(name, LOCAL).desktop_fields(fields)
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

static FOR_DESKTOP: LazyLock<HashMap<&'static str, DesktopRequest>> = LazyLock::new(|| {
    SECTIONS
        .into_iter()
        .flatten()
        .filter_map(Request::for_desktop)
        .collect()
});

/// What the GPUI app may ask through its relay, by the name the app uses.
pub(crate) fn desktop_request(method: &str) -> Option<&'static DesktopRequest> {
    FOR_DESKTOP.get(method)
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

    /// The answers themselves are in the snapshot of the relay. This finds a
    /// row that is not in it.
    #[test]
    fn requests_of_the_gpui_app_are_complete() {
        let snapshot = include_str!("../../native_management_bridge/request_snapshot.txt");
        let known: Vec<&str> = snapshot
            .lines()
            .filter(|line| !line.contains("\trefused\t"))
            .filter_map(|line| line.split('\t').next())
            .collect();
        let mut seen = std::collections::HashSet::new();
        for request in all().filter(|request| request.desktop.is_some()) {
            let name = request.name;
            let (method, desktop) = request.for_desktop().unwrap_or_else(|| panic!("{name}"));
            assert!(seen.insert(method), "{method} is listed twice");
            assert!(known.contains(&method), "{method} is not in the snapshot");
            assert!(!desktop.names_session || desktop.accepts("managementSessionId"));
            assert!(!desktop.names_generation || desktop.accepts("generation"));
            for field in desktop.without {
                assert!(desktop.fields.contains(field), "{method} {field}");
            }
        }
        assert_eq!(seen.len(), known.len());
    }

    /// A phone and the GPUI app show the same chat, so what only a phone may
    /// send is named here and not forgotten.
    #[test]
    fn what_a_phone_may_send_and_the_gpui_app_may_not_is_known() {
        let mut only_phone = Vec::new();
        for request in all().filter(|request| request.management.is_some()) {
            let method = request.name.strip_prefix(MANAGEMENT_PREFIX).unwrap();
            match request.desktop {
                None => only_phone.push(method.to_owned()),
                Some(row) => {
                    only_phone.extend(row.without.iter().map(|field| format!("{method}.{field}")))
                }
            }
        }
        assert_eq!(
            only_phone,
            [
                "access",
                "deleteLeadTodo",
                "leadTodos",
                "prompt.meanwhile",
                "roomNotices",
                "saveBotSchedule.deliverToGroupChat",
                "saveBotSchedule.countdownSeconds",
                "saveLeadTodo",
            ]
        );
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
