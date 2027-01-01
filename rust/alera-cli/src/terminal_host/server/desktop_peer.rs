//! Tells whether a local connection comes from a desktop app of Alera that
//! neither a Terminal nor a Bot started. Asked once for each connection.
//!
//! This only raises the bar: a program of the same user can still pose as one,
//! so nothing here proves that the user is at the keyboard.

#![cfg_attr(not(any(windows, test)), allow(dead_code))]

use std::net::SocketAddr;

/// What the Host reads of one process.
#[derive(Clone)]
pub(super) struct Seen {
    pub parent: u32,
    /// The file name of its program, in small letters.
    pub name: String,
    pub created: u64,
    /// The Flutter engine lies beside it, as beside Alera Classic and never
    /// beside the command line of the same name.
    pub flutter: bool,
    /// In a group of a Terminal or a Bot Worker.
    pub grouped: bool,
}

pub(super) trait Processes {
    /// None when no process has this number. An error when it cannot be read.
    fn process(&mut self, pid: u32) -> Result<Option<Seen>, String>;
}

const COMMAND_LINE: [&str; 2] = ["alera.exe", "alera-dev.exe"];
const GPUI: [&str; 2] = ["aleranative.exe", "alera-gpui-desktop.exe"];
const ANCESTORS: usize = 32;

fn command_line(process: &Seen) -> bool {
    COMMAND_LINE.contains(&process.name.as_str()) && !process.flutter
}

/// `peer` holds the other end of the connection. Classic connects itself; the
/// GPUI app connects through the command line it starts.
pub(super) fn is_desktop_app(processes: &mut impl Processes, peer: u32) -> Result<bool, String> {
    let Some(peer) = processes.process(peer)? else {
        return Ok(false);
    };
    let app = if command_line(&peer) {
        match processes.process(peer.parent)? {
            // A younger one only took the number of the real parent.
            Some(parent) if parent.created <= peer.created => {
                if !GPUI.contains(&parent.name.as_str()) {
                    return Ok(false);
                }
                parent
            }
            _ => return Ok(false),
        }
    } else if COMMAND_LINE.contains(&peer.name.as_str()) {
        peer.clone()
    } else {
        return Ok(false);
    };
    if peer.grouped || app.grouped {
        return Ok(false);
    }
    // The Host, a PTY Worker or a Bot Worker above it started it, also where
    // there is no group to ask.
    let mut child = app;
    for _ in 0..ANCESTORS {
        let Some(parent) = processes.process(child.parent).unwrap_or(None) else {
            return Ok(true);
        };
        if parent.created > child.created {
            return Ok(true);
        }
        if command_line(&parent) {
            return Ok(false);
        }
        child = parent;
    }
    Ok(false)
}

/// False when it cannot be told, which is always so outside Windows.
pub(super) async fn connected_from_desktop_app(local: SocketAddr, peer: SocketAddr) -> bool {
    #[cfg(windows)]
    {
        let asked =
            tokio::task::spawn_blocking(move || super::desktop_peer_windows::check(local, peer));
        match asked.await {
            Ok(Ok(desktop)) => desktop,
            Ok(Err(error)) => {
                tracing::warn!("cannot tell which program connected: {error}");
                false
            }
            Err(error) => {
                tracing::warn!("cannot tell which program connected: {error}");
                false
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (local, peer);
        false
    }
}

#[cfg(test)]
#[path = "desktop_peer_tests.rs"]
mod tests;
