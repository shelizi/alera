//! Gives a Bot that outlived an update the tools of this Host. The MCP server
//! beside its program is still the one it was started with, and a program asks
//! for the list of tools only once.
//!
//! Claude Code can exchange that server while it runs, so nothing else of the
//! conversation changes. Any other program has to open its conversation again,
//! which happens only after it was quiet for a while.
use super::*;
use crate::management_acp_transport::ToolsNow;
use crate::management_tool_access::{catalog_for, Caller};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// Work an Agent left running is not visible here, so it gets some time.
#[cfg(not(test))]
pub(super) const REOPEN_AFTER: Duration = Duration::from_secs(5 * 60);
#[cfg(test)]
pub(super) const REOPEN_AFTER: Duration = Duration::from_millis(200);

const KEPT: &str = "This Bot could not get the new tools of Alera. It goes on in the same conversation with its earlier ones.";
const LOST: &str = "This Bot lost its Alera tools during an update. Its program is started again when it is idle and continues the same conversation.";

/// Names the tools this Host has for one kind of conversation. The version
/// counts too, because the server carries out some of the tools itself.
pub(super) fn current(caller: Caller) -> &'static str {
    static CURRENT: OnceLock<HashMap<Caller, String>> = OnceLock::new();
    let current = CURRENT.get_or_init(|| {
        let name = |caller| {
            let mut digest = Sha256::new();
            digest.update(env!("CARGO_PKG_VERSION"));
            digest.update(catalog_for(caller).to_string());
            (caller, hex::encode(digest.finalize()))
        };
        Caller::ALL.into_iter().map(name).collect()
    });
    &current[&caller]
}

#[derive(Default)]
pub(super) struct ToolsOfAgent {
    /// None for one that was started before this was written down.
    pub(super) has: Option<String>,
    /// The kind of conversation it is now. The Host says so again whenever it
    /// takes one over, so it is not saved.
    pub(super) caller: Caller,
    /// What the new server was started with, while its answer is awaited.
    offered: Option<&'static str>,
    /// This Host tried already. The next one may try again.
    asked: bool,
    /// Neither the new nor the earlier server runs.
    lost: bool,
    /// For the group chat.
    note: Option<&'static str>,
}

impl State {
    fn has_older_tools(&self) -> bool {
        self.mcp_token.is_some() && self.tools.has.as_deref() != Some(current(self.tools.caller))
    }

    fn exchanges_tools(&self) -> bool {
        self.provider == ManagementProvider::Claude
            && self.connection == Some(ManagementConnection::Native)
    }

    pub(super) fn renewed(&mut self, now: ToolsNow) {
        let offered = self.tools.offered.take();
        match now {
            ToolsNow::New => {
                // It may have become another kind of conversation meanwhile.
                let has = offered.unwrap_or_else(|| current(self.tools.caller));
                self.tools.has = Some(has.to_owned());
            }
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
        let awaits = s.tools.offered.is_some();
        if s.tools.asked || awaits || !between_turns || !s.exchanges_tools() || !s.has_older_tools()
        {
            return Ok(false);
        }
        s.tools.asked = true;
        s.tools.offered = Some(current(s.tools.caller));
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
    quiet: Duration,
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
            lifecycle::reclaim_after(&shared, &commands, quiet);
        } else {
            state(&shared).renewed(ToolsNow::Former);
        }
    });
}

impl ManagementAgent {
    /// Says what kind of conversation this is. One that runs with the tools of
    /// another kind gets its own between two turns.
    pub(crate) fn set_tool_caller(&self, id: &str, caller: Caller) {
        let mut callers = self.callers.lock().unwrap_or_else(|p| p.into_inner());
        callers.insert(id.to_owned(), caller);
        drop(callers);
        let Some(run) = self.named.get(id).filter(|_| self.named_is_active(id)) else {
            return;
        };
        let exchanges = {
            let mut s = state(&run.shared);
            if s.tools.caller == caller {
                return;
            }
            s.tools.caller = caller;
            // The last answer was about other tools.
            s.tools.asked = false;
            if !s.has_older_tools() {
                return;
            }
            s.exchanges_tools()
        };
        if exchanges {
            // During a turn it is offered at the end, also when this is lost.
            let _ = run.commands.try_send(Command::ExchangeTools);
        } else if let Some(persistence) = &run.persistence {
            // It is told what it became as well, so it does not wait long.
            reopen_when_quiet(
                &run.shared,
                &run.commands,
                persistence,
                lifecycle::RELOAD_AFTER,
            );
        }
    }

    pub(super) fn tool_caller(&self, id: &str) -> Caller {
        let callers = self.callers.lock().unwrap_or_else(|p| p.into_inner());
        callers.get(id).copied().unwrap_or_default()
    }

    /// The conversations whose kind matters now.
    pub(crate) fn running_chats(&self) -> Vec<String> {
        let running = self.named.keys().filter(|id| self.named_is_active(id));
        running.cloned().collect()
    }

    /// What the user should know about the tools of this conversation, once.
    pub(crate) fn take_tools_note(&self, id: &str) -> Option<&'static str> {
        state(&self.named.get(id)?.shared).tools.note.take()
    }
}

#[cfg(test)]
#[path = "newer_tools_tests.rs"]
mod tests;
