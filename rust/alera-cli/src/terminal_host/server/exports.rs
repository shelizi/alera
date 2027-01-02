//! What the rest of the crate takes from the Host server.

pub(crate) use super::actor::TERMINAL_INPUT_BACKPRESSURE_CODE;
pub(crate) use super::client_kind::ClientKind;
pub(crate) use super::disconnect_reason::DisconnectReason;
pub(crate) use super::dispatch_profiles::{custom_executable, dispatch_profiles_now};
pub(crate) use super::local_native_terminal_checkpoint::portable_grok_home_for_launcher;
#[cfg(not(test))]
pub(crate) use super::local_native_terminal_checkpoint::portable_grok_installation_root_for_launcher;
pub use super::management_access_desk::AccessDesk;
#[cfg(test)]
pub(crate) use super::management_mobile_requests::mobile_fields as mobile_management_fields;
pub(crate) use super::request_route_policy::MobilePromptFileOperation;
pub(crate) use super::request_route_policy::MobilePromptImageOperation;
pub(crate) use super::request_route_policy::MobileWorkspaceFileOperation;
pub(crate) use super::request_table::{desktop_request, DesktopRequest};
pub use super::server_command::ServerCommand;
pub use super::server_runner::{run_terminal_host_server, TerminalHostExit};
