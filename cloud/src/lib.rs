pub mod accounts;
pub mod api;
pub mod api_models;
pub mod auth;
pub mod config;
pub mod configuration;
pub mod database;
pub mod error;
mod external_oauth;
pub mod fcm;
pub mod google_credentials;
pub mod google_oidc;
pub mod maintenance;
// Staged gateway routing; intentionally no public HTTP listener yet.
mod local_credentials;
#[allow(dead_code)]
mod mcp_relay;
#[allow(dead_code)]
mod mcp_websocket;
pub mod mobile;
#[allow(dead_code)]
mod mobile_relay;
pub mod oauth;
pub mod private;
mod private_admission;
mod private_api;
mod private_listener;
mod private_maintenance;
#[allow(dead_code)]
mod private_postgres_api;
#[allow(dead_code)]
mod private_postgres_maintenance;
#[allow(dead_code)]
mod private_postgres_store;
mod private_sqlite_migrations;
pub mod push;
pub mod quota;
pub mod relay;
pub mod runtimes;
pub mod signing;
#[allow(dead_code)]
mod sqlite_api;
#[allow(dead_code)]
mod sqlite_store;
pub mod state;

#[cfg(test)]
pub mod test_support;

pub use api::router;
pub use config::AppConfig;
pub use state::AppState;
