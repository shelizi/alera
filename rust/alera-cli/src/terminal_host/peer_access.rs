//! What other computers of the account may do on this one. This Host decides
//! it alone, again for every request, and never from what the server says.
//! Requests of another computer end here: they do not reach the dispatcher
//! of phones and apps.
use alera_core::runtime::{
    PeerAccessSettings, PeerAuditEntry, PeerSource, PeerSourceState, RuntimeStore,
};
use chrono::Utc;
use std::sync::Mutex;
use tokio::sync::watch;

pub(crate) mod connection;
pub(crate) mod pairing;
pub(crate) mod requests;
pub(crate) mod scope;
#[cfg(test)]
mod tests;

pub(crate) const PEER_PROTOCOL_VERSION: u32 = 1;
pub(crate) const PEER_FILES_FEATURE: &str = "peerFilesV1";
/// Who is in charge of work, and messages, answers and more to running work.
pub(crate) const PEER_LEAD_WORK_FEATURE: &str = "peerLeadWorkV1";
/// A model and thinking level for new work, and `peer.models`.
pub(crate) const PEER_MODEL_CHOICE_FEATURE: &str = "peerModelChoiceV1";
/// `peer.results`, `peer.diff` and `peer.fetch`: what work changed and named.
pub(crate) const PEER_RESULTS_FEATURE: &str = "peerResultsV1";
const MAX_NAME: usize = 64;

/// Who is at the other end. The encrypted connection proved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PeerIdentity {
    pub account_id: String,
    pub runtime_id: String,
    pub public_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// This computer accepts no work, or it cannot tell.
    Closed,
    Revoked,
    New,
    KeyChanged,
    Allowed(PeerSource),
}

pub(crate) struct PeerAccess {
    store: RuntimeStore,
    pairing: Mutex<pairing::Incoming>,
    /// Wakes every open connection after a change of the permissions.
    changed: watch::Sender<()>,
}

/// Names of another computer are shown to the user, so nothing in them may
/// hide or reorder text.
pub(crate) fn shown_name(name: &str) -> String {
    visible(name).chars().take(MAX_NAME).collect()
}

pub(crate) fn visible(text: &str) -> String {
    let hidden = |c: &char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let text: String = text.chars().filter(|c| !hidden(c)).collect();
    text.trim().to_owned()
}

impl PeerAccess {
    pub(crate) fn new(store: RuntimeStore) -> Self {
        Self {
            store,
            pairing: Default::default(),
            changed: watch::channel(()).0,
        }
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// Every open connection checks again whether it may stay.
    pub(crate) fn permissions_changed(&self) {
        self.changed.send_replace(());
    }

    async fn settings(&self) -> Option<PeerAccessSettings> {
        match self.store.peer_access_settings().await {
            Ok(settings) => Some(settings).filter(PeerAccessSettings::is_open),
            Err(error) => {
                tracing::warn!("the permissions of other computers were not read: {error}");
                None
            }
        }
    }

    pub(crate) async fn is_open(&self) -> bool {
        self.settings().await.is_some()
    }

    /// Approved even when the allow list is closed. A revoked or changed key is absent.
    pub(crate) async fn approved_source(&self, peer: &PeerIdentity) -> Option<PeerSource> {
        match self
            .store
            .peer_source_with_key(&peer.account_id, &peer.runtime_id, &peer.public_key)
            .await
        {
            Ok(Some(source)) if source.state == PeerSourceState::Allowed => Some(source),
            Ok(_) => None,
            Err(error) => {
                tracing::warn!("the approval of another computer was not read: {error}");
                None
            }
        }
    }

    pub(crate) async fn standing(&self, peer: &PeerIdentity) -> Standing {
        if !self.is_open().await {
            return Standing::Closed;
        }
        let known = self
            .store
            .peer_source_with_key(&peer.account_id, &peer.runtime_id, &peer.public_key)
            .await;
        match known {
            Ok(None) => Standing::New,
            Ok(Some(source)) => match source.state {
                PeerSourceState::Allowed => Standing::Allowed(source),
                PeerSourceState::KeyChanged => Standing::KeyChanged,
                PeerSourceState::Revoked => Standing::Revoked,
            },
            Err(error) => {
                tracing::warn!("the approval of another computer was not read: {error}");
                Standing::Closed
            }
        }
    }

    pub(crate) async fn audit(&self, entry: PeerAuditEntry) {
        if let Err(error) = self.store.record_peer_audit(&entry, Utc::now()).await {
            tracing::warn!("an action of another computer was not recorded: {error}");
        }
    }
}
