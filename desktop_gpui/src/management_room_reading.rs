//! Reads the group chat through the relay: the first answer whole, then only
//! what changed. `tests/live_runtime_host.rs` runs this against a real Host.
use crate::{
    management_room_updates::RoomCopies, management_rooms::RoomPage,
    management_runtime_bridge::ManagementRelay,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// The answer to `method`, whole even when only its changes were sent.
fn ask(
    relay: &ManagementRelay,
    copies: &Mutex<RoomCopies>,
    method: &'static str,
    key: &str,
    payload: Value,
) -> std::io::Result<Arc<Value>> {
    // A program that starts again knows nothing of it, so it is asked twice.
    for _ in 0..2 {
        let asked = copies.lock().unwrap().ask(key, payload.clone());
        let answer = relay.request(method, asked);
        let mut copies = copies.lock().unwrap();
        // Another Host may have taken over that does not know the field.
        let answer = answer.inspect_err(|_| copies.forget())?;
        if let Some(whole) = copies.take(key, answer) {
            return Ok(whole);
        }
    }
    Err(std::io::ErrorKind::InvalidData.into())
}

pub fn ask_rooms(
    relay: &ManagementRelay,
    copies: &Mutex<RoomCopies>,
) -> std::io::Result<Arc<Value>> {
    let answer = ask(relay, copies, "rooms", "rooms", json!({}))?;
    let mut features = answer["room"]["features"].as_array().into_iter().flatten();
    let tells = features.any(|name| name == "updates");
    copies.lock().unwrap().allow(tells);
    Ok(answer)
}

/// The newest page and its version, without the page when `shown` is that one.
pub fn ask_page(
    relay: &ManagementRelay,
    copies: &Mutex<RoomCopies>,
    payload: Value,
    shown: Option<&str>,
) -> std::io::Result<(Option<RoomPage>, Option<String>)> {
    let key = format!("page {payload}");
    let answer = ask(relay, copies, "roomMessages", &key, payload)?;
    let version = copies.lock().unwrap().version(&key).map(str::to_owned);
    if version.is_some() && version.as_deref() == shown {
        return Ok((None, version));
    }
    let page = RoomPage::read(&answer);
    let page = page.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    Ok((Some(page), version))
}
