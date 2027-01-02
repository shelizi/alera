use super::*;

fn installed(path: &str, custom: bool) -> AgentProfile {
    let description = if custom {
        "A custom executable chosen in the settings."
    } else {
        ""
    };
    serde_json::from_value(serde_json::json!({
        "id": "installed:claude",
        "name": "Claude Code",
        "sortOrder": 0,
        "agentType": "claude",
        "command": path,
        "launchMode": "managed",
        "managedConfig": {},
        "customPrompt": "",
        "description": description,
        "revision": 0,
        "createdAt": "1970-01-01T00:00:00Z",
        "updatedAt": "1970-01-01T00:00:00Z",
    }))
    .unwrap()
}

#[test]
fn a_custom_executable_needs_consent_for_that_exact_path() {
    assert!(profile_risks(&installed("/usr/bin/claude", false)).is_empty());
    let wrapper = installed("/opt/wrapper", true);
    let mut settings = PeerAccessSettings {
        all_agents: true,
        ..Default::default()
    };
    assert!(!profile_allowed(&settings, &wrapper));
    settings
        .profiles
        .insert(wrapper.id.clone(), profile_risks(&wrapper));
    assert!(profile_allowed(&settings, &wrapper));
    assert!(!profile_allowed(&settings, &installed("/opt/other", true)));
}
