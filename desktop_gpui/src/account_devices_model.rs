//! Devices of the private cloud account: what they are called, what may be done
//! with them, and which of them the user was already asked about.
use crate::native_i18n::{tr, UiLocale};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAction {
    Approve,
    Disable,
    Remove,
}

/// Title, warning and button of the question before a change.
pub struct DeviceQuestion {
    pub title: &'static str,
    pub warning: &'static str,
    pub confirm: &'static str,
}

impl DeviceAction {
    pub fn id(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Disable => "disable",
            Self::Remove => "remove",
        }
    }

    pub fn question(self) -> DeviceQuestion {
        match self {
            Self::Approve => DeviceQuestion {
                title: "Approve Device",
                warning: "Approve it only if you just signed in there and it shows the same key fingerprint. It will be able to use every approved desktop of this account.",
                confirm: "Approve",
            },
            Self::Disable => DeviceQuestion {
                title: "Turn Off Access",
                warning: "Its connections end within moments. You can approve it again later.",
                confirm: "Turn Off Access",
            },
            Self::Remove => DeviceQuestion {
                title: "Remove Device",
                warning: "It is signed out. To use it again, sign in there and approve it as a new device.",
                confirm: "Remove",
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountDevice {
    pub kind: String,
    pub id: String,
    pub name: String,
    platform: &'static str,
    pub approved: bool,
    pub online: bool,
    created_at: Option<String>,
    last_seen_at: Option<String>,
    last_ip: Option<String>,
    public_key: Option<String>,
    fingerprint: Option<String>,
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn local_time(value: &Value) -> Option<String> {
    let time = chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
    let local = time.with_timezone(&chrono::Local);
    Some(local.format("%Y-%m-%d %H:%M").to_string())
}

impl AccountDevice {
    fn read(value: &Value) -> Option<Self> {
        let kind = value["kind"].as_str()?.to_owned();
        let id = value["id"].as_str()?.to_owned();
        Some(Self {
            name: value["name"].as_str().unwrap_or(&id).to_owned(),
            platform: match (kind.as_str(), value["platform"].as_str()) {
                ("runtime", _) => "Desktop",
                (_, Some("web")) => "Browser",
                _ => "Phone",
            },
            approved: value["approved"] == true,
            online: value["online"] == true,
            created_at: local_time(&value["createdAt"]),
            last_seen_at: local_time(&value["lastSeenAt"]),
            last_ip: text(&value["lastIp"]),
            public_key: text(&value["publicKey"]),
            fingerprint: text(&value["fingerprint"]),
            kind,
            id,
        })
    }

    /// The fingerprint to compare, of a device that can be approved now. It
    /// registers its key while signing in, and only then can be reviewed.
    pub fn awaiting_fingerprint(&self) -> Option<&str> {
        if self.approved || self.public_key.is_none() {
            return None;
        }
        self.fingerprint.as_deref()
    }

    pub fn platform_name(&self, locale: UiLocale) -> String {
        tr(locale, self.platform)
    }

    /// Address, sign-up and last connection, each with its name.
    pub fn facts(&self, locale: UiLocale) -> [String; 3] {
        [
            ("IP", &self.last_ip),
            ("Added", &self.created_at),
            ("Last connected", &self.last_seen_at),
        ]
        .map(|(name, value)| {
            let value = value.clone().unwrap_or_else(|| tr(locale, "Unknown"));
            format!("{}: {value}", tr(locale, name))
        })
    }

    /// The paragraphs of the question, each with its lines.
    pub fn review(&self, action: DeviceAction, locale: UiLocale) -> Vec<Vec<String>> {
        let mut review = vec![
            vec![format!("{}: {}", self.platform_name(locale), self.name)],
            self.facts(locale).to_vec(),
        ];
        if action == DeviceAction::Approve {
            review.extend(self.fingerprint.clone().map(|print| vec![print]));
        }
        review.push(vec![tr(locale, action.question().warning)]);
        review
    }

    /// The payload of `account.devices.change`. The server refuses an approval
    /// when the key is no longer the reviewed one.
    pub fn change(&self, action: DeviceAction) -> Value {
        let value = match action {
            DeviceAction::Approve => self.public_key.as_deref().unwrap_or_default(),
            DeviceAction::Disable | DeviceAction::Remove => "",
        };
        json!({"action": action.id(), "kind": self.kind, "id": self.id, "value": value})
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceReport {
    /// False while this desktop itself waits for approval.
    pub approved: bool,
    pub fingerprint: String,
    runtime_id: String,
    devices: Vec<AccountDevice>,
}

impl DeviceReport {
    pub fn read(value: &Value) -> Self {
        let mut devices: Vec<_> = value["devices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(AccountDevice::read)
            .collect();
        devices.sort_by_key(|device| device.approved);
        Self {
            approved: value["approved"] == true,
            fingerprint: value["fingerprint"].as_str().unwrap_or_default().to_owned(),
            runtime_id: value["runtimeId"].as_str().unwrap_or_default().to_owned(),
            devices,
        }
    }

    /// Those that need a decision come first.
    pub fn devices(&self) -> &[AccountDevice] {
        &self.devices
    }

    fn is_this_desktop(&self, device: &AccountDevice) -> bool {
        device.kind == "runtime" && device.id == self.runtime_id
    }

    pub fn state(&self, device: &AccountDevice) -> &'static str {
        if self.is_this_desktop(device) {
            "This desktop"
        } else if device.awaiting_fingerprint().is_some() {
            "Waiting for approval"
        } else if !device.approved {
            "Has not finished signing in"
        } else if device.online {
            "Online"
        } else {
            "Approved"
        }
    }

    pub fn actions(&self, device: &AccountDevice) -> Vec<DeviceAction> {
        let mut actions = Vec::new();
        if device.awaiting_fingerprint().is_some() {
            actions.push(DeviceAction::Approve);
        }
        if device.approved && !self.is_this_desktop(device) {
            actions.push(DeviceAction::Disable);
        }
        // Removal is permanent for a device id, and a desktop keeps its id.
        if device.kind != "runtime" {
            actions.push(DeviceAction::Remove);
        }
        actions
    }
}

/// Which waiting devices were already offered since the app started. It goes by
/// key, so a device that signs in anew is offered again.
#[derive(Default)]
pub struct DeviceQuestions {
    asked: HashSet<String>,
    open: bool,
}

impl DeviceQuestions {
    /// The next device to ask about, which counts as asked from now on.
    pub fn next(&mut self, report: &DeviceReport) -> Option<AccountDevice> {
        if self.open || !report.approved {
            return None;
        }
        let device = report.devices.iter().find(|device| {
            device
                .awaiting_fingerprint()
                .is_some_and(|print| !self.asked.contains(print))
        })?;
        self.asked.extend(device.fingerprint.clone());
        self.open = true;
        Some(device.clone())
    }

    pub fn closed(&mut self) {
        self.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCALES: [UiLocale; 3] = [
        UiLocale::TraditionalChinese,
        UiLocale::SimplifiedChinese,
        UiLocale::Japanese,
    ];

    fn waiting(id: &str, print: &str) -> Value {
        json!({"kind": "mobile", "id": id, "name": "Chrome", "platform": "web",
            "approved": false, "online": false, "createdAt": "2026-12-31T00:00:00Z",
            "lastSeenAt": null, "lastIp": " 10.0.0.2 ", "publicKey": format!("key-{print}"),
            "fingerprint": print})
    }

    fn report(devices: Value) -> DeviceReport {
        DeviceReport::read(&json!({"approved": true, "runtimeId": "rt-1",
            "fingerprint": "own", "devices": devices}))
    }

    #[test]
    fn each_waiting_device_is_asked_about_once() {
        let mut questions = DeviceQuestions::default();
        let two = report(json!([waiting("web-1", "aa"), waiting("web-2", "bb")]));
        assert_eq!(questions.next(&two).unwrap().id, "web-1");
        assert_eq!(questions.next(&two), None, "one question at a time");
        questions.closed();
        assert_eq!(questions.next(&two).unwrap().id, "web-2");
        questions.closed();
        assert_eq!(questions.next(&two), None, "later means later");
        let renewed = report(json!([waiting("web-1", "cc")]));
        assert_eq!(questions.next(&renewed).unwrap().id, "web-1");
    }

    #[test]
    fn nothing_is_asked_that_cannot_be_approved_here() {
        let mut questions = DeviceQuestions::default();
        let mut unfinished = waiting("web-1", "aa");
        unfinished["publicKey"] = Value::Null;
        let mut approved = waiting("web-2", "bb");
        approved["approved"] = json!(true);
        assert_eq!(questions.next(&report(json!([unfinished, approved]))), None);
        let blocked = DeviceReport::read(&json!({"approved": false, "runtimeId": "rt-1",
            "fingerprint": "own", "devices": [waiting("web-3", "dd")]}));
        assert_eq!(questions.next(&blocked), None);
    }

    #[test]
    fn states_and_actions_match_classic() {
        let report = report(json!([
            {"kind": "runtime", "id": "rt-1", "name": "Office", "approved": true, "online": true},
            {"kind": "runtime", "id": "rt-2", "approved": true, "online": true},
            {"kind": "mobile", "id": "phone", "name": "Pixel", "platform": "phone", "approved": true},
            {"kind": "mobile", "id": "web-0", "name": "Edge", "platform": "web", "approved": false},
            waiting("web-1", "aa"),
            {"kind": "mobile"},
        ]));
        let seen: Vec<_> = report
            .devices()
            .iter()
            .map(|device| {
                (
                    device.name.as_str(),
                    device.platform_name(UiLocale::English),
                    report.state(device),
                    report.actions(device),
                )
            })
            .collect();
        use DeviceAction::{Approve, Disable, Remove};
        let expected: Vec<(&str, String, &str, Vec<DeviceAction>)> = [
            (
                "Edge",
                "Browser",
                "Has not finished signing in",
                vec![Remove],
            ),
            (
                "Chrome",
                "Browser",
                "Waiting for approval",
                vec![Approve, Remove],
            ),
            ("Office", "Desktop", "This desktop", vec![]),
            ("rt-2", "Desktop", "Online", vec![Disable]),
            ("Pixel", "Phone", "Approved", vec![Disable, Remove]),
        ]
        .into_iter()
        .map(|(name, platform, state, actions)| (name, platform.to_owned(), state, actions))
        .collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn a_review_names_the_device_and_the_key_to_compare() {
        let report = report(json!([waiting("web-1", "aa")]));
        let device = &report.devices()[0];
        let review = device.review(DeviceAction::Approve, UiLocale::English);
        assert_eq!(review.len(), 4);
        assert_eq!(review[0], ["Browser: Chrome"]);
        assert_eq!(review[1][0], "IP: 10.0.0.2");
        assert!(review[1][1].starts_with("Added: 202"));
        assert_eq!(review[1][2], "Last connected: Unknown");
        assert_eq!(review[2], ["aa"]);
        assert!(review[3][0].contains("same key fingerprint"));
        let removal = device.review(DeviceAction::Remove, UiLocale::English);
        assert!(!removal.contains(&vec!["aa".to_owned()]));
        assert_eq!(
            device.change(DeviceAction::Approve),
            json!({"action": "approve", "kind": "mobile", "id": "web-1", "value": "key-aa"})
        );
        for action in [DeviceAction::Disable, DeviceAction::Remove] {
            assert_eq!(device.change(action)["value"], "");
        }
    }

    #[test]
    fn questions_and_states_are_translated() {
        let mut texts = vec![
            "This desktop",
            "Waiting for approval",
            "Has not finished signing in",
            "Online",
            "Approved",
            "Browser",
            "Phone",
            "Desktop",
            "Later",
        ];
        for action in [
            DeviceAction::Approve,
            DeviceAction::Disable,
            DeviceAction::Remove,
        ] {
            let question = action.question();
            texts.extend([question.title, question.warning, question.confirm]);
        }
        for source in texts {
            assert_eq!(tr(UiLocale::English, source), source);
            for locale in LOCALES {
                assert_ne!(tr(locale, source), source, "{source} {}", locale.tag());
            }
        }
        assert_eq!(tr(UiLocale::TraditionalChinese, "Approve"), "核准");
        assert_eq!(tr(UiLocale::TraditionalChinese, "Later"), "稍後");
    }
}
