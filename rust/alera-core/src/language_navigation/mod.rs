//! Shared local LSP navigation for desktop clients and the Runtime Host.
//!
//! The caller owns workspace authorization, reviewed local provider selection,
//! and session lifecycle. The engine never accepts an executable from a
//! remote request or discovers/installs a server.
pub mod npm;
pub mod approval;
pub mod providers;
pub mod server;
pub mod watch;
pub mod workspace;
