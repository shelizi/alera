//! Gives a Bot that outlived an update the tools of this Host. The MCP server
//! beside its program is still the one it was started with, and a program asks
//! for the list of tools only once.
//!
//! Claude Code can exchange that server while it runs, so nothing else of the
//! conversation changes. Any other program has to open its conversation again,
//! which happens only after it was quiet for a while.
use super::*;
use crate::management_acp_transport::ToolsNow;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// Work an Agent left running is not visible here, so it gets some time.
#[cfg(not(test))]
const REOPEN_AFTER: Duration = Duration::from_secs(5 * 60);
#[cfg(test)]
const REOPEN_AFTER: Duration = Duration::from_millis(200);

const KEPT: &str = "This Bot could not get the new tools of Alera. It goes on in the same conversation with its earlier ones.";
const LOST: &str = "This Bot lost its Alera tools during an update. Its program is started again when it is idle and continues the same conversation.";

/// Names the tools of this Host. The version counts too, because the server
/// carries out some of the tools itself.
pub(super) fn current() -> &'static str {
    static CURRENT: OnceLock<String> = OnceLock::new();
    CURRENT.get_or_init(|| {
        let mut digest = Sha256::new();
        digest.update(env!("CARGO_PKG_VERSION"));
        digest.update(crate::management_mcp::catalog().to_string());
        hex::encode(digest.finalize())
    })
}

#[derive(Default)]
pub(super) struct ToolsOfAgent {
    /// None for one that was started before this was written down.
    pub(super) has: Option<String>,
    /// This Host tried already. The next one may try again.
    asked: bool,
    /// Neither the new nor the earlier server runs.
    lost: bool,
    /// For the group chat.
    note: Option<&'static str>,
}

impl State {
    fn has_older_tools(&self) -> bool {
        self.mcp_token.is_some() && self.tools.has.as_deref() != Some(current())
    }

    fn exchanges_tools(&self) -> bool {
        self.provider == ManagementProvider::Claude
            && self.connection == Some(ManagementConnection::Native)
    }

    fn renewed(&mut self, now: ToolsNow) {
        match now {
            ToolsNow::New => self.tools.has = Some(current().to_owned()),
            ToolsNow::Former => self.tools.note = Some(KEPT),
            ToolsNow::Missing => {
                self.tools.lost = true;
                self.tools.note = Some(LOST);
            }
        }
        if self.tools.note.is_some() {
            tracing::warn!("a Bot could not get the tools of this Host");
            self.notify_changed();
        } else {
            tracing::info!("a Bot got the tools of this Host");
        }
    }
}

/// Call between two turns, before the next message leaves. True when the
/// program has to end, so that its conversation can be opened again.
pub(super) async fn offer<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    persistence: Option<&SessionPersistence>,
) -> Result<bool, AcpError> {
    let Some(persistence) = persistence else {
        return Ok(false);
    };
    {
        let mut s = state(shared);
        if s.tools.lost {
            if !s.reclaimable() {
                return Ok(false);
            }
            s.phase = Phase::Stopping;
            revoke_run_admission(&mut s);
            s.shutdown_outcome = Some("pending");
            return Ok(true);
        }
        let between_turns = s.phase == Phase::Ready && s.turn.is_none() && s.pending.is_empty();
        if s.tools.asked || !between_turns || !s.exchanges_tools() || !s.has_older_tools() {
            return Ok(false);
        }
        s.tools.asked = true;
    }
    let Ok(servers) =
        management_mcp_servers(shared, &persistence.folder, ManagementProvider::Claude)
    else {
        state(shared).renewed(ToolsNow::Former);
        return Ok(false);
    };
    timeout(WRITE_TIMEOUT, session.renew_tools(&servers))
        .await
        .map_err(|_| AcpError::Timeout)??;
    Ok(false)
}

pub(super) async fn answered<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    persistence: Option<&SessionPersistence>,
    now: ToolsNow,
) -> Result<bool, AcpError> {
    state(shared).renewed(now);
    offer(shared, session, persistence).await
}

/// For a program that cannot exchange its tools. It is closed only when it
/// could be started again, or else it goes on as it is.
pub(super) fn reopen_when_quiet(
    shared: &Shared,
    commands: &mpsc::Sender<Command>,
    persistence: &SessionPersistence,
) {
    let (provider, connection) = {
        let s = state(shared);
        if !s.has_older_tools() || s.exchanges_tools() {
            return;
        }
        (s.provider, s.connection)
    };
    let store = persistence.store.clone();
    let (shared, commands) = (Arc::downgrade(shared), commands.downgrade());
    tokio::spawn(async move {
        let adapter = match store.management_preferences().await {
            Ok(stored) => stored.preferences.adapter_paths.get(&provider).cloned(),
            Err(_) => None,
        };
        let found = tokio::task::spawn_blocking(move || {
            let adapter = adapter.map(PathBuf::from);
            let found = find_launch(provider, adapter, connection, Patience::Start);
            found.launch.is_some()
        });
        let found = found.await.unwrap_or(false);
        let (Some(shared), Some(commands)) = (shared.upgrade(), commands.upgrade()) else {
            return;
        };
        if found && state(&shared).load_session {
            lifecycle::reclaim_after(&shared, &commands, REOPEN_AFTER);
        } else {
            state(&shared).renewed(ToolsNow::Former);
        }
    });
}

impl ManagementAgent {
    /// What the user should know about the tools of this conversation, once.
    pub(crate) fn take_tools_note(&self, id: &str) -> Option<&'static str> {
        state(&self.named.get(id)?.shared).tools.note.take()
    }
}

#[cfg(test)]
#[path = "newer_tools_tests.rs"]
mod tests;
