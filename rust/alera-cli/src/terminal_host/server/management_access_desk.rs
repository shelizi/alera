//! Answers what a phone or browser may do with Bots and the group chat before
//! the question gets in line behind other work of the Host, which may wait for
//! the database. It only tells: every request that does something is still
//! checked by [`ServerActor`](super::ServerActor) against the stored settings.
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::{
    ManagementMobileAccess, ManagementPreferences, ManagementPreferencesSnapshot, RuntimeStore,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use tokio::time::Instant;

use super::management_mobile_requests::require_paired_device;
use crate::management_native::resolve_launch;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{error_response, event, ok_response};

const REQUEST: &str = "mobile.management.access";
/// Carries nothing: whoever hears it asks again.
const CHANGED: &str = "managementAccessChanged";
/// Anything longer is another request that only mentions this one.
const LONGEST_REQUEST: usize = 512;
const MAX_OPEN: usize = 4;
/// Clients give up after ten seconds.
const READ_WITHIN: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 2_000 });
/// Searching PATH for every question would be slow on Windows.
const INSTALLED_FOR: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct AccessDesk {
    state: Mutex<State>,
    searching: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct State {
    guests: HashMap<u64, Guest>,
    /// The newest settings read or saved here.
    preferences: Option<ManagementPreferencesSnapshot>,
    installed: Option<Installed>,
    /// Counts [`AccessDesk::forget_agents`], so a search that began before it
    /// is not remembered.
    forgotten: u64,
}

/// A client that signed in. Its handle keeps the connection open, so it has to
/// be forgotten when the Host lets the client go.
struct Guest {
    handle: ClientHandle,
    store: RuntimeStore,
    device_id: String,
    /// Whether the Relay vouches for it instead of the list of paired devices.
    relayed: bool,
    /// Whether the last look at the paired devices still allowed it.
    confirmed: bool,
    open: usize,
    last_asked: Option<DateTime<Utc>>,
}

/// Agents found on this computer, for the preferences they were found with.
#[derive(Clone)]
struct Installed {
    at: Instant,
    revision: u64,
    paths: BTreeMap<ManagementProvider, String>,
    agents: Vec<ManagementProvider>,
}

impl Installed {
    fn is_fresh(&self, revision: u64) -> bool {
        self.revision == revision && self.at.elapsed() < INSTALLED_FOR
    }
}

/// The ID of a question about access. Everything else is left to the Host.
fn question_id(line: &str) -> Option<i64> {
    if line.len() > LONGEST_REQUEST || !line.contains(REQUEST) {
        return None;
    }
    let request: Value = serde_json::from_str(line).ok()?;
    let asks = request["type"] == REQUEST && request["payload"].as_object()?.is_empty();
    asks.then(|| request["id"].as_i64()).flatten()
}

pub(super) fn access_answer(
    preferences: &ManagementPreferences,
    agents: &[ManagementProvider],
) -> Value {
    let mode = preferences.mobile_access;
    let enabled = mode != ManagementMobileAccess::Disabled;
    let review = mode == ManagementMobileAccess::Review;
    json!({
        "enabled": enabled,
        "mode": mode,
        "canControl": review || mode == ManagementMobileAccess::Control,
        "canReview": review,
        "defaultProvider": preferences.default_provider.filter(|_| enabled),
        "mcpEnabled": enabled && preferences.mcp_enabled,
        "providers": if enabled { agents } else { &[] },
    })
}

impl AccessDesk {
    /// Answers `line` if it asks about access and its client signed in.
    /// Otherwise the Host has to handle it.
    pub fn ask(self: &Arc<Self>, client_id: u64, line: &str) -> bool {
        let Some(request_id) = question_id(line) else {
            return false;
        };
        let (store, device) = {
            let mut state = self.state();
            let Some(guest) = state.guests.get_mut(&client_id) else {
                return false;
            };
            if guest.open >= MAX_OPEN {
                return false;
            }
            guest.open += 1;
            guest.last_asked = Some(Utc::now());
            let device = (!guest.relayed).then(|| guest.device_id.clone());
            (guest.store.clone(), device)
        };
        let desk = self.clone();
        tokio::spawn(async move {
            desk.answer(client_id, request_id, &store, device.as_deref())
                .await;
        });
        true
    }

    async fn answer(
        self: &Arc<Self>,
        client_id: u64,
        request_id: i64,
        store: &RuntimeStore,
        device: Option<&str>,
    ) {
        let mut stored = match self.read(client_id, store, device).await {
            Ok(stored) => stored,
            Err(error) => {
                self.reply(client_id, error_response(request_id, &error));
                return;
            }
        };
        loop {
            let agents = self.agents(&stored).await;
            let mut state = self.state();
            // Searching takes a while, and access may have been taken back.
            match state.newer_than(stored.revision) {
                Some(newer) => stored = newer,
                None => {
                    let answer = access_answer(&stored.preferences, &agents);
                    state.reply(client_id, ok_response(request_id, answer));
                    return;
                }
            }
        }
    }

    async fn read(
        &self,
        client_id: u64,
        store: &RuntimeStore,
        device: Option<&str>,
    ) -> HostResult<ManagementPreferencesSnapshot> {
        let unavailable = || HostError::state("Management preferences unavailable.");
        let read = async {
            if let Some(device) = device {
                require_paired_device(store, device).await?;
            }
            store
                .management_preferences()
                .await
                .map_err(|_| unavailable())
        };
        let read = tokio::time::timeout(READ_WITHIN, read).await;
        let mut state = self.state();
        match read {
            Ok(read) => {
                if let Some(guest) = state.guests.get_mut(&client_id) {
                    guest.confirmed = read.is_ok();
                }
                Ok(state.learn(read?))
            }
            // Every connection to the database is taken. A change made by this
            // Host is known here already.
            Err(_) => state
                .guests
                .get(&client_id)
                .filter(|guest| guest.confirmed)
                .and(state.preferences.clone())
                .ok_or_else(unavailable),
        }
    }

    /// What was found last while somebody only looks, so that nobody waits for
    /// a search that mostly finds the same.
    async fn agents(
        self: &Arc<Self>,
        stored: &ManagementPreferencesSnapshot,
    ) -> Vec<ManagementProvider> {
        if stored.preferences.mobile_access == ManagementMobileAccess::Disabled {
            return Vec::new();
        }
        let known = self.known_agents();
        match known.filter(|known| known.paths == stored.preferences.adapter_paths) {
            Some(known) => {
                if !known.is_fresh(stored.revision) {
                    self.search_in_background(stored.clone());
                }
                known.agents
            }
            None => self.installed(stored.revision, &stored.preferences).await,
        }
    }

    fn search_in_background(self: &Arc<Self>, stored: ManagementPreferencesSnapshot) {
        let desk = self.clone();
        tokio::spawn(async move {
            let Ok(_searching) = desk.searching.try_lock() else {
                return;
            };
            let before = desk.known_agents().map(|known| known.agents);
            let found = desk.search(stored.revision, &stored.preferences).await;
            if before.as_ref() != Some(&found) {
                desk.state().announce();
            }
        });
    }

    pub(super) async fn installed(
        &self,
        revision: u64,
        preferences: &ManagementPreferences,
    ) -> Vec<ManagementProvider> {
        let fresh = || self.known_agents().filter(|known| known.is_fresh(revision));
        if let Some(known) = fresh() {
            return known.agents;
        }
        let _searching = self.searching.lock().await;
        match fresh() {
            Some(known) => known.agents,
            None => self.search(revision, preferences).await,
        }
    }

    async fn search(
        &self,
        revision: u64,
        preferences: &ManagementPreferences,
    ) -> Vec<ManagementProvider> {
        let paths = preferences.adapter_paths.clone();
        let configured = paths.clone();
        let forgotten = self.state().forgotten;
        let agents = tokio::task::spawn_blocking(move || {
            ManagementProvider::ALL
                .into_iter()
                .filter(|provider| {
                    let configured = configured.get(provider).map(std::path::PathBuf::from);
                    resolve_launch(*provider, configured, None).is_some()
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        let mut state = self.state();
        if state.forgotten == forgotten {
            state.installed = Some(Installed {
                at: Instant::now(),
                revision,
                paths,
                agents: agents.clone(),
            });
        }
        agents
    }

    /// The next question looks for the Agents again.
    pub(super) fn forget_agents(&self) {
        let mut state = self.state();
        state.installed = None;
        state.forgotten += 1;
    }

    #[cfg(test)]
    pub(crate) fn test_found(&self, revision: u64, agents: Vec<ManagementProvider>) {
        self.state().installed = Some(Installed {
            at: Instant::now(),
            revision,
            paths: BTreeMap::new(),
            agents,
        });
    }

    #[cfg(test)]
    pub(crate) fn test_admit(&self, client_id: u64, handle: ClientHandle, store: RuntimeStore) {
        self.admit(client_id, handle, store, "relay".into(), true);
    }

    fn known_agents(&self) -> Option<Installed> {
        self.state().installed.clone()
    }

    fn reply(&self, client_id: u64, response: Value) {
        self.state().reply(client_id, response);
    }

    pub(super) fn admit(
        &self,
        client_id: u64,
        handle: ClientHandle,
        store: RuntimeStore,
        device_id: String,
        relayed: bool,
    ) {
        let guest = Guest {
            handle,
            store,
            device_id,
            relayed,
            confirmed: false,
            open: 0,
            last_asked: None,
        };
        self.state().guests.insert(client_id, guest);
    }

    pub(super) fn forget(&self, client_id: u64) {
        self.state().guests.remove(&client_id);
    }

    pub(super) fn forget_device(&self, device_id: &str) {
        self.state()
            .guests
            .retain(|_, guest| guest.device_id != device_id);
    }

    /// Settings that were just stored count from here on, and everybody hears
    /// that they changed.
    pub(super) fn saved(&self, stored: &ManagementPreferencesSnapshot) {
        let mut state = self.state();
        state.learn(stored.clone());
        state.announce();
    }

    /// Questions answered here never reach the Host, which shows when a
    /// relayed device was last heard.
    pub(super) fn last_asked(&self, client_id: u64) -> Option<DateTime<Utc>> {
        self.state().guests.get(&client_id)?.last_asked
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|held| held.into_inner())
    }
}

impl State {
    /// A read may end after a newer value was saved.
    fn learn(&mut self, read: ManagementPreferencesSnapshot) -> ManagementPreferencesSnapshot {
        let newer = self.newer_than(read.revision);
        newer.unwrap_or_else(|| self.preferences.insert(read).clone())
    }

    fn newer_than(&self, revision: u64) -> Option<ManagementPreferencesSnapshot> {
        self.preferences
            .clone()
            .filter(|known| known.revision > revision)
    }

    /// Says nothing to a client that was let go in the meantime.
    fn reply(&mut self, client_id: u64, response: Value) {
        if let Some(guest) = self.guests.get_mut(&client_id) {
            guest.open = guest.open.saturating_sub(1);
            let _ = guest.handle.send_control(response.into());
        }
    }

    fn announce(&self) {
        for guest in self.guests.values() {
            let _ = guest.handle.send_control(event(CHANGED, json!({})).into());
        }
    }
}

#[cfg(test)]
#[path = "management_access_desk_tests.rs"]
mod tests;
