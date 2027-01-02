//! What the asking side knows about another computer of the account, as the
//! Host tells it through `peerHosts.*`.
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerHost {
    pub runtime_id: String,
    pub name: String,
    pub online: bool,
    /// `new`, `confirmed`, `keyChanged` or `removed`.
    pub state: String,
    /// How many projects it offered at the last look, `None` before one.
    pub offered: Option<u64>,
    pub offered_agents: Option<u64>,
}

/// What `peerHosts.refresh` found out about a confirmed computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerHostLook {
    pub state: String,
    pub offered: Option<u64>,
    pub offered_agents: Option<u64>,
}

impl PeerHost {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            runtime_id: value["runtimeId"].as_str()?.to_owned(),
            name: value["name"].as_str().unwrap_or_default().to_owned(),
            online: value["online"] == true,
            state: value["state"].as_str().unwrap_or("new").to_owned(),
            offered: value["offered"].as_u64(),
            offered_agents: value["offeredAgents"].as_u64(),
        })
    }
}

impl PeerHostLook {
    pub fn read(value: &Value) -> Self {
        Self {
            state: value["state"].as_str().unwrap_or_default().to_owned(),
            offered: value["offered"].as_u64(),
            offered_agents: value["offeredAgents"].as_u64(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerHostStanding {
    Unpaired,
    Checking,
    Waiting,
    Expired,
    Paired,
    NeedsUpdate,
    NotAccepting,
    Refused,
    KeyChanged,
    Removed,
    Offline,
    Busy,
    Unreachable,
}

/// `look` is the newest answer of the computer itself, if it was asked.
pub fn peer_host_standing(host: &PeerHost, look: Option<&PeerHostLook>) -> PeerHostStanding {
    use PeerHostStanding::*;
    match host.state.as_str() {
        "removed" => return Removed,
        "keyChanged" => return KeyChanged,
        "new" => return if host.online { Unpaired } else { Offline },
        _ => {}
    }
    match look.map(|look| look.state.as_str()) {
        Some("allowed") => Paired,
        Some("waiting") => Waiting,
        Some("pairingExpired") => Expired,
        Some("keyChanged") => KeyChanged,
        Some("offline") => Offline,
        Some("refusedOrOutdated" | "invalid_request" | "unknown_request") => NeedsUpdate,
        Some("notAccepting") => NotAccepting,
        Some("revoked" | "not_approved") => Refused,
        Some("busy") => Busy,
        None if !host.online => Offline,
        None if host.offered.is_some() => Paired,
        None => Checking,
        Some(_) => Unreachable,
    }
}

/// The button that starts pairing, where it can help.
pub fn connect_label(standing: PeerHostStanding) -> Option<&'static str> {
    use PeerHostStanding::*;
    match standing {
        Unpaired => Some("Connect"),
        Waiting | Expired | KeyChanged | Refused | NeedsUpdate => Some("Connect Again"),
        _ => None,
    }
}

/// The label of a standing and what it means, as source sentences.
pub fn standing_words(standing: PeerHostStanding) -> (&'static str, &'static str) {
    use PeerHostStanding::*;
    match standing {
        Unpaired => ("Not Paired", "Connect and compare six digits on both computers."),
        Checking => ("Checking", "Asking this computer how it stands."),
        Waiting => (
            "Waiting For Approval",
            "Approve the request on that computer under Settings, Other Computers. A request ends after five minutes.",
        ),
        Expired => (
            "Request Expired",
            "It was not approved in time. Connect again and approve it on that computer.",
        ),
        Paired => (
            "Paired",
            "Projects offered: {count}. Choose one in the group chat to give it work.",
        ),
        NeedsUpdate => (
            "Needs Update",
            "It refused the connection or needs a newer Alera. Update Alera there and refresh.",
        ),
        NotAccepting => (
            "Not Accepting Work",
            "Turn on Accept Work From Other Computers there.",
        ),
        Refused => (
            "Access Refused",
            "It no longer accepts work from this computer. Remove this computer from its list there, then connect again.",
        ),
        KeyChanged => ("New Key", "Its key changed. Connect again and compare the digits."),
        Removed => ("Removed From Account", "It is no longer a computer of this account."),
        Offline => (
            "Offline",
            "Open Alera there and let it accept work from other computers.",
        ),
        Busy => ("Busy", "It is busy. Refresh in a moment."),
        Unreachable => ("Unreachable", "Its state could not be read. Refresh."),
    }
}

/// Why no computer can be paired, from what the server answered.
pub fn server_problem(server: &str) -> Option<&'static str> {
    match server {
        "ok" => None,
        "serverOutdated" => Some(
            "Your private server is too old to pair computers. Update the server, then refresh.",
        ),
        "thisDeviceNotApproved" => Some(
            "This computer is not approved in the account yet. Approve it under Account, then refresh.",
        ),
        _ => Some("The server cannot be reached. Check that it runs, then refresh."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_computer_stands_by_what_was_last_heard() {
        let host = |state: &str, online: bool, offered: Option<u64>| {
            PeerHost::read(&json!({
                "runtimeId":"studio","online":online,"state":state,"offered":offered
            }))
            .unwrap()
        };
        let look = |state: &str| PeerHostLook::read(&json!({ "state": state }));
        use PeerHostStanding::*;
        assert_eq!(peer_host_standing(&host("new", true, None), None), Unpaired);
        assert_eq!(peer_host_standing(&host("new", false, None), None), Offline);
        let confirmed = host("confirmed", true, None);
        assert_eq!(peer_host_standing(&confirmed, None), Checking);
        assert_eq!(
            peer_host_standing(&confirmed, Some(&look("waiting"))),
            Waiting
        );
        let expired = peer_host_standing(&confirmed, Some(&look("pairingExpired")));
        assert_eq!(expired, Expired);
        assert_eq!(connect_label(expired), Some("Connect Again"));
        assert_eq!(
            peer_host_standing(&confirmed, Some(&look("refusedOrOutdated"))),
            NeedsUpdate
        );
        assert_eq!(
            peer_host_standing(&host("confirmed", true, Some(0)), None),
            Paired
        );
        assert_eq!(connect_label(Paired), None);
    }
}
