pub mod accounts;
pub mod api;
pub mod api_models;
pub mod auth;
pub mod config;
pub mod configuration;
pub mod error;
pub mod fcm;
pub mod google_credentials;
pub mod google_oidc;
pub mod maintenance;
// Staged gateway routing; intentionally no public HTTP listener yet.
#[allow(dead_code)]
mod mcp_relay;
#[allow(dead_code)]
mod mcp_websocket;
#[allow(dead_code)]
mod mobile_relay;
#[allow(dead_code)]
mod sqlite_store;
#[allow(dead_code)]
mod sqlite_api;
pub mod mobile;
pub mod oauth;
pub mod push;
pub mod private;
mod private_admission;
mod private_listener;
mod private_maintenance;
pub mod quota;
pub mod relay;
pub mod runtimes;
pub mod signing;
pub mod state;

#[cfg(test)]
pub mod test_support;

pub use api::router;
pub use config::AppConfig;
pub use state::AppState;
