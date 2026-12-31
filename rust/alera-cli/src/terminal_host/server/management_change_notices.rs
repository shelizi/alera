//! Who is told when a conversation, the Bots or what the group chat shows
//! changed. A notice names what to read again and never carries content.
use super::{client_delivery::LocalClientRole, ClientKind, ServerActor};
use crate::terminal_host::protocol::event;
use alera_core::runtime::MobileDevicePermission;
use serde_json::{json, Value};

/// Events about something `rooms` shows as well: the worktrees and Agents work
/// can start in, and the names of the other computers.
const SHOWN_IN_ROOM: [&str; 5] = [
    "projectsChanged",
    "workspacesChanged",
    "agentProfilesChanged",
    "runtimeSettingsChanged",
    "accountDevicesChanged",
];

impl ServerActor {
    /// The desktop apps, and the phones that may ask for `method`.
    async fn management_recipients(&self, method: &str) -> Vec<u64> {
        let mut recipients = Vec::new();
        let mut phones = Vec::new();
        for (client_id, client) in &self.clients {
            if !client.authenticated || client.hears_only_notices() {
                continue;
            }
            match client.kind {
                ClientKind::Local if client.local_role == LocalClientRole::App => {
                    recipients.push(*client_id);
                }
                ClientKind::Mobile => phones.push((
                    *client_id,
                    client.mobile_device_id.clone(),
                    client.relay_client_id.clone(),
                )),
                _ => {}
            }
        }
        if phones.is_empty() {
            return recipients;
        }
        let stored = self.runtime_store.management_preferences().await;
        let permitted = stored.is_ok_and(|stored| {
            super::management_mobile_requests::permitted(stored.preferences.mobile_access, method)
        });
        if !permitted {
            return recipients;
        }
        for (client_id, device_id, relay_id) in phones {
            let Some(device_id) = device_id.filter(|id| !id.is_empty()) else {
                continue;
            };
            let allowed = if let Some(relay) = relay_id {
                relay == device_id
            } else {
                let device = self.runtime_store.find_mobile_device(&device_id).await;
                device.ok().flatten().is_some_and(|device| {
                    device.revoked_at.is_none()
                        && device.permission == MobileDevicePermission::FullControl
                })
            };
            if allowed {
                recipients.push(client_id);
            }
        }
        recipients
    }

    async fn notice_management(&self, method: &str, message: Value) {
        let recipients = self.management_recipients(method).await;
        if !recipients.is_empty() {
            self.broadcast(&recipients, message);
        }
    }

    /// Tells authorized local desktop apps and allowed mobile devices that one
    /// conversation changed.
    pub(super) async fn notice_management_session(&self, session_id: &str) {
        let changed = json!({"managementSessionId": session_id});
        self.notice_management("sessionStatus", event("managementSessionChanged", changed))
            .await;
    }

    /// Call after anything `bots` shows was saved: a Bot, a schedule and its
    /// last run, or which Bot leads. The group chat names Bots too.
    pub(super) async fn notice_bots(&self, revision: u64) {
        let changed = json!({"revision": revision});
        self.notice_management("bots", event("managementBotsChanged", changed))
            .await;
        self.notice_room(None);
        self.tell_tool_callers().await;
    }

    /// The same when only the lead became another one.
    pub(super) async fn notice_lead(&self) {
        if let Ok(all) = self.runtime_store.management_bots().await {
            self.notice_bots(all.revision).await;
        }
    }

    /// The group chat shows what the Agents that answer in it do and wait for.
    pub(super) async fn notice_room_of(&self, session_id: &str) {
        if !self.rooms.enabled {
            return;
        }
        let chats = self.runtime_store.room_chats().await.unwrap_or_default();
        if chats.iter().any(|chat| chat.chat_id == session_id) {
            self.notice_room(None);
        }
    }

    /// Follows an event of the whole Host.
    pub(super) fn notice_room_after(&self, name: &str) {
        if self.rooms.enabled && SHOWN_IN_ROOM.contains(&name) {
            self.notice_room(None);
        }
    }
}

#[cfg(test)]
#[path = "management_change_notices_tests.rs"]
mod tests;
