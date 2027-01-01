//! Telling a connected computer that a grant ended. It answers `mcp.revoked`
//! after storing that. Without the answer the frame is sent again on the next
//! connection.
use super::{
    encode_frame, McpRelay, RuntimeKey, RuntimeLink, CLIENT, MAX_CALL_FRAME, MAX_OUTBOUND,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use uuid::Uuid;

/// What was sent on one connection, and whether the computer answered.
pub(super) type Sent = HashMap<Uuid, bool>;

impl McpRelay {
    /// True once the computer has confirmed the revocation. Until then this
    /// sends it once per connection and is asked again later.
    pub(crate) fn revoke(&self, account: Uuid, runtime: &str, grant: Uuid) -> bool {
        let key = RuntimeKey {
            account,
            runtime: runtime.to_owned(),
        };
        let Ok(frame) = encode_frame(
            &json!({"type":"mcp.revoke","grantId":grant}),
            MAX_CALL_FRAME,
        ) else {
            return false;
        };
        let Ok(mut state) = self.0.state.lock() else {
            return false;
        };
        state.prune(chrono::Utc::now().timestamp());
        let Some(link) = state.links.get_mut(&key).filter(|link| link.speaks_v2) else {
            return false;
        };
        match link.revocations.get(&grant) {
            Some(true) => {
                link.revocations.remove(&grant);
                return true;
            }
            Some(false) => return false,
            None => {}
        }
        // Leave room for calls and their cancellations.
        if link.tx.capacity() > MAX_OUTBOUND / 2 && link.tx.try_send(frame).is_ok() {
            link.revocations.insert(grant, false);
        }
        false
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRevoked {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "grantId")]
    grant: Uuid,
}

fn decode_revoked(frame: &[u8]) -> Option<Uuid> {
    let payload = frame
        .strip_prefix(&(CLIENT.len() as u16).to_be_bytes())?
        .strip_prefix(CLIENT)?;
    if payload.len() > MAX_CALL_FRAME {
        return None;
    }
    let message: WireRevoked = serde_json::from_slice(payload).ok()?;
    (message.kind == "mcp.revoked").then_some(message.grant)
}

impl RuntimeLink {
    /// Called once the Host announced version 2 in its handshake.
    pub(crate) fn speak_v2(&self) {
        if let Ok(mut state) = self.relay.0.state.lock() {
            if let Some(link) = state.links.get_mut(&self.key) {
                if link.id == self.id {
                    link.speaks_v2 = true;
                }
            }
        }
    }

    /// True when `frame` is the computer's confirmation of a revocation.
    pub(super) fn accept_revoked(&self, frame: &[u8]) -> bool {
        let Some(grant) = decode_revoked(frame) else {
            return false;
        };
        if let Ok(mut state) = self.relay.0.state.lock() {
            let sent = state
                .links
                .get_mut(&self.key)
                .filter(|link| link.id == self.id)
                .and_then(|link| link.revocations.get_mut(&grant));
            // A confirmation nothing asked for changes nothing.
            if let Some(confirmed) = sent {
                *confirmed = true;
            }
        }
        true
    }
}
