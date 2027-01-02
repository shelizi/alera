use std::collections::BTreeSet;

use serde_json::{json, Value};

pub const MIN_PEER_CONCURRENT: u64 = 1;
pub const MAX_PEER_CONCURRENT: u64 = 8;
pub const MIN_PEER_DAILY_LIMIT: u64 = 1;
pub const MAX_PEER_DAILY_LIMIT: u64 = 1000;

/// Returns true when every risk reported by a profile is present in `agreed`.
pub fn profile_consent_complete(risks: &[String], agreed: Option<&BTreeSet<String>>) -> bool {
    let Some(agreed) = agreed else {
        return false;
    };
    risks.iter().all(|risk| agreed.contains(risk))
}

/// Returns true when moving from `current` to `next` turns access off.
pub fn is_settings_closing(current: &Value, next: &Value) -> bool {
    current["enabled"] == true && next["enabled"] != true
}

/// As the Host decides it: an Agent that acts without asking needs its own
/// confirmation, also when all Agents are allowed.
pub fn allows_profile(all: bool, risks: &[String], agreed: Option<&BTreeSet<String>>) -> bool {
    match agreed {
        Some(agreed) => risks.iter().all(|risk| agreed.contains(risk)),
        None => all && risks.is_empty(),
    }
}

/// The risks the Host reports for one profile of its status.
pub fn profile_risks(profile: &Value) -> Vec<String> {
    let risks = profile["risks"].as_array().into_iter().flatten();
    risks.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The profiles that act without asking and have no consent that covers what
/// they do now: their ID, name and risks.
pub fn unconsented_profiles(
    snapshot: &Value,
    agreed: &std::collections::BTreeMap<String, BTreeSet<String>>,
) -> Vec<(String, String, Vec<String>)> {
    let profiles = snapshot["profiles"].as_array().into_iter().flatten();
    profiles
        .filter_map(|profile| {
            let id = profile["id"].as_str()?;
            let risks = profile_risks(profile);
            if risks.is_empty() || profile_consent_complete(&risks, agreed.get(id)) {
                return None;
            }
            let name = profile["name"].as_str().unwrap_or(id);
            Some((id.to_owned(), name.to_owned(), risks))
        })
        .collect()
}

/// Whether the computer name the Host tells goes into the field. What the user
/// typed and did not save stays.
pub fn takes_host_name(typed: &str, installed: Option<&str>, host: &str) -> bool {
    match installed {
        None => true,
        Some(installed) => installed != host && (typed == installed || typed == host),
    }
}

/// What is still missing before another computer can give this one work, from
/// what the Host saved.
pub fn missing_setup(snapshot: &Value) -> Vec<&'static str> {
    let settings = &snapshot["settings"];
    let items = |key: &str| snapshot[key].as_array().into_iter().flatten();
    let chosen = |id: &Value| {
        settings["projectIds"]
            .as_array()
            .is_some_and(|ids| ids.contains(id))
    };
    let mut missing = Vec::new();
    if settings["enabled"] != true {
        missing.push("Accepting work from other computers is off.");
    }
    if !items("projects").any(|p| settings["allProjects"] == true || chosen(&p["id"])) {
        missing.push("No project is open to other computers.");
    }
    let allowed = items("profiles").any(|profile| {
        let id = profile["id"].as_str().unwrap_or_default();
        let agreed = settings["profiles"][id].as_array().map(|risks| {
            risks
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<BTreeSet<_>>()
        });
        allows_profile(
            settings["allAgents"] == true,
            &profile_risks(profile),
            agreed.as_ref(),
        )
    });
    if !allowed {
        missing.push("No Agent is allowed for other computers.");
    }
    missing
}

/// Clamp user-entered numeric limits to the Host-enforced bounds.
pub fn parse_bounded_limit(raw: &str, min: u64, max: u64) -> Option<u64> {
    let value = raw.trim().parse::<u64>().ok()?;
    (min..=max).contains(&value).then_some(value)
}

/// Canonical settings object suitable for `peerAccess.update` comparisons.
pub fn settings_with_changes(
    base: &Value,
    enabled: bool,
    project_ids: &BTreeSet<String>,
    profiles: &std::collections::BTreeMap<String, BTreeSet<String>>,
    max_concurrent: u64,
    daily_limit: u64,
    (all_projects, all_agents): (bool, bool),
) -> Value {
    let _ = base;
    let projects: Vec<Value> = project_ids.iter().cloned().map(Value::String).collect();
    let mut profile_map = serde_json::Map::new();
    for (id, risks) in profiles {
        let list: Vec<Value> = risks.iter().cloned().map(Value::String).collect();
        profile_map.insert(id.clone(), Value::Array(list));
    }
    let mut settings = json!({
        "enabled": enabled,
        "projectIds": projects,
        "profiles": Value::Object(profile_map),
        "maxConcurrent": max_concurrent,
        "dailyLimit": daily_limit,
    });
    // Left out when off, as the Host writes them.
    for (key, on) in [("allProjects", all_projects), ("allAgents", all_agents)] {
        if on {
            settings[key] = Value::Bool(true);
        }
    }
    settings
}

/// Human-readable localization key for a risk marker emitted by the Host.
pub fn risk_description_key(marker: &str) -> Option<&'static str> {
    if marker.starts_with("command:") {
        return Some("Uses a custom launch command that Alera cannot inspect.");
    }
    if marker.starts_with("customExecutable:") {
        return Some("Runs a custom executable chosen in the settings.");
    }
    match marker {
        "unknownAgent" => Some("Uses an unknown agent type whose approvals Alera cannot verify."),
        "noKnownApprovals" => Some("Does not declare known approval settings."),
        "bypassApprovalsAndSandbox" => Some("Bypasses approvals and sandbox checks."),
        "dangerFullAccess" => Some("Grants full unrestricted filesystem and system access."),
        "neverAsk" => Some("Never asks before running actions."),
        "bypassPermissions" => Some("Bypasses permission prompts."),
        "dontAsk" => Some("Runs actions without asking for confirmation."),
        "allowSkipPermissions" => Some("Allows skipping permission prompts."),
        "allowAll" => Some("Automatically allows all tool actions."),
        "autopilot" => Some("Runs autonomously in autopilot mode."),
        "noAskUser" => Some("Proceeds without asking the user."),
        "force" => Some("Forces tool execution without approval prompts."),
        "sandboxDisabled" => Some("Runs with the sandbox disabled."),
        "trustWorkspace" => Some("Automatically trusts the workspace."),
        "skipPermissions" => Some("Skips permission checks."),
        "autoApprove" => Some("Automatically approves actions."),
        "projectTrust" => Some("Automatically approves project trust prompts."),
        "dangerous" => Some("Uses dangerous mode without permission prompts."),
        "smart" => Some("Uses smart auto-approval mode."),
        "smartApprove" => Some("Automatically approves actions classified as safe."),
        "acceptEdits" => Some("Changes files without asking."),
        _ => None,
    }
}

pub fn error_message_key(raw: &str) -> Option<&'static str> {
    if raw.contains("peer_settings_changed") || raw.contains("settings changed in the meantime") {
        Some("The settings changed in the meantime. Refresh and try again.")
    } else if raw.contains("project_not_found") || raw.contains("project is gone") {
        Some("A selected project is no longer available.")
    } else if raw.contains("profile_not_found") || raw.contains("profile is gone") {
        Some("A selected agent profile is no longer available.")
    } else if raw.contains("profile_risks_not_confirmed") {
        Some("Confirm every risk for each selected agent profile before saving.")
    } else if raw.contains("pairing_expired") {
        Some("This pairing request has expired. Start again on the other computer.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_i18n::{tr, UiLocale};

    #[test]
    fn consent_and_closing_checks_match_host_contract() {
        let risks = vec!["bypassPermissions".to_owned(), "dontAsk".to_owned()];
        assert!(!profile_consent_complete(&risks, None));
        let partial = BTreeSet::from(["bypassPermissions".to_owned()]);
        assert!(!profile_consent_complete(&risks, Some(&partial)));
        let complete = BTreeSet::from(["bypassPermissions".to_owned(), "dontAsk".to_owned()]);
        assert!(profile_consent_complete(&risks, Some(&complete)));

        let open = json!({"enabled": true, "projectIds": ["p1"]});
        let disabled = json!({"enabled": false, "projectIds": ["p1"]});
        let empty = json!({"enabled": true, "projectIds": []});
        assert!(is_settings_closing(&open, &disabled));
        assert!(!is_settings_closing(&open, &empty));
        assert!(allows_profile(true, &[], None));
        assert!(!allows_profile(true, &risks, None));
        assert!(allows_profile(false, &risks, Some(&complete)));
        assert!(!is_settings_closing(
            &open,
            &json!({"enabled": true, "projectIds": ["p2"]})
        ));
    }

    #[test]
    fn switching_to_all_agents_asks_about_the_unconfirmed_ones() {
        let snapshot = json!({"profiles":[
            {"id":"safe","name":"Safe","risks":[]},
            {"id":"agreed","name":"Agreed","risks":["force"]},
            {"id":"new","name":"New","risks":["force"]},
        ]});
        let agreed = std::collections::BTreeMap::from([(
            "agreed".to_owned(),
            BTreeSet::from(["force".to_owned()]),
        )]);
        let asked = unconsented_profiles(&snapshot, &agreed);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, "new");
    }

    #[test]
    fn a_typed_computer_name_is_not_overwritten() {
        assert!(takes_host_name("", None, "Studio"));
        assert!(takes_host_name("Studio", Some("Studio"), "Laptop"));
        assert!(takes_host_name("Laptop", Some("Studio"), "Laptop"));
        assert!(!takes_host_name("Half typ", Some("Studio"), "Laptop"));
        assert!(!takes_host_name("Half typ", Some("Studio"), "Studio"));
    }

    #[test]
    fn bounded_limit_validates_host_ranges() {
        assert_eq!(
            parse_bounded_limit("1", MIN_PEER_CONCURRENT, MAX_PEER_CONCURRENT),
            Some(1)
        );
        assert_eq!(
            parse_bounded_limit("8", MIN_PEER_CONCURRENT, MAX_PEER_CONCURRENT),
            Some(8)
        );
        assert_eq!(
            parse_bounded_limit("9", MIN_PEER_CONCURRENT, MAX_PEER_CONCURRENT),
            None
        );
        assert_eq!(
            parse_bounded_limit("0", MIN_PEER_DAILY_LIMIT, MAX_PEER_DAILY_LIMIT),
            None
        );
        assert_eq!(
            parse_bounded_limit("1000", MIN_PEER_DAILY_LIMIT, MAX_PEER_DAILY_LIMIT),
            Some(1000)
        );
        assert_eq!(
            parse_bounded_limit("1001", MIN_PEER_DAILY_LIMIT, MAX_PEER_DAILY_LIMIT),
            None
        );
        assert_eq!(parse_bounded_limit("abc", 1, 8), None);
    }

    #[test]
    fn all_risk_markers_and_errors_are_translated() {
        let markers = [
            "unknownAgent",
            "noKnownApprovals",
            "command:0123456789abcdef",
            "bypassApprovalsAndSandbox",
            "dangerFullAccess",
            "neverAsk",
            "bypassPermissions",
            "dontAsk",
            "allowSkipPermissions",
            "allowAll",
            "autopilot",
            "noAskUser",
            "force",
            "sandboxDisabled",
            "trustWorkspace",
            "skipPermissions",
            "autoApprove",
            "projectTrust",
            "dangerous",
            "smart",
            "smartApprove",
        ];
        for marker in markers {
            let key = risk_description_key(marker).expect(marker);
            for locale in UiLocale::ALL {
                let text = tr(locale, key);
                assert!(!text.trim().is_empty());
                assert!(!text.contains('—'));
                if locale != UiLocale::English {
                    assert_ne!(text, key, "{locale:?} missing {key}");
                }
            }
        }
        assert_eq!(risk_description_key("unknownCustomMarker"), None);
        for raw in [
            "peer_settings_changed",
            "project_not_found",
            "profile_not_found",
            "profile_risks_not_confirmed",
            "pairing_expired",
        ] {
            let key = error_message_key(raw).expect(raw);
            for locale in &UiLocale::ALL[1..] {
                assert_ne!(tr(*locale, key), key, "{locale:?} missing {key}");
            }
        }
    }
}
