//! Typed privacy boundary for manual private configuration uploads.
use serde_json::{json, Value};

const RULES: &[(&str, &str)] = &[
    ("/desktop/settings/general/confirmProjectRemoval", "bool"),
    ("/desktop/settings/general/confirmWorkspaceRemoval", "bool"),
    ("/desktop/settings/general/showTrayIcon", "bool"),
    ("/desktop/settings/general/showDockBadge", "bool"),
    ("/desktop/settings/general/showTrayBadge", "bool"),
    (
        "/desktop/settings/general/autoArchiveWorkspacesAfterDays",
        "int:0:10000",
    ),
    ("/desktop/settings/terminal/fontSize", "number:8:48"),
    ("/desktop/settings/terminal/lineHeight", "number:0.8:2.4"),
    ("/desktop/settings/terminal/paddingX", "number:0:200"),
    ("/desktop/settings/terminal/paddingY", "number:0:200"),
    ("/desktop/settings/terminal/cursorOpacity", "number:0:1"),
    ("/desktop/settings/terminal/backgroundOpacity", "number:0:1"),
    ("/desktop/settings/terminal/fontWeight", "int:100:900"),
    (
        "/desktop/settings/terminal/tuiScrollSensitivity",
        "int:1:10",
    ),
    ("/desktop/settings/terminal/cursorBlink", "bool"),
    ("/desktop/settings/terminal/showComposerByDefault", "bool"),
    (
        "/desktop/settings/terminal/cursorShape",
        "block|bar|underline",
    ),
    (
        "/desktop/settings/terminal/toolbarCorner",
        "topLeft|topRight|bottomLeft|bottomRight",
    ),
    ("/desktop/settings/editor/tabSize", "int:1:16"),
    ("/desktop/settings/editor/autosaveDelaySeconds", "int:1:60"),
    ("/desktop/settings/editor/autosaveEnabled", "bool"),
    (
        "/desktop/settings/agents/agentStatusNotificationsEnabled",
        "bool",
    ),
    (
        "/desktop/settings/agents/agentStatusFinishedNotificationsEnabled",
        "bool",
    ),
    ("/desktop/settings/agents/showTabTitlesInSidebar", "bool"),
    (
        "/desktop/settings/agents/showTaskSummariesInSidebar",
        "bool",
    ),
    ("/mobile/dictation/rewriteMode", "off|cleanUp|summarize"),
    (
        "/mobile/dictation/language",
        "null|zh|en|ja|ko|zh-TW|zh-CN|en-US|en-GB|ja-JP|ko-KR",
    ),
];

fn valid(value: &Value, rule: &str) -> bool {
    if rule == "bool" {
        return value.is_boolean();
    }
    let mut parts = rule.split(':');
    if let (Some(kind), Some(min), Some(max), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    {
        let (Ok(min), Ok(max)) = (min.parse::<f64>(), max.parse::<f64>()) else {
            return false;
        };
        if kind == "int" && value.as_u64().is_none() {
            return false;
        }
        return value
            .as_f64()
            .is_some_and(|n| n.is_finite() && (min..=max).contains(&n));
    }
    if value.is_null() {
        return rule.split('|').any(|s| s == "null");
    }
    value
        .as_str()
        .is_some_and(|s| s != "null" && rule.split('|').any(|allowed| allowed == s))
}
fn set_path(root: &mut Value, path: &str, value: &Value) {
    let mut target = root;
    let mut segments = path.trim_start_matches('/').split('/').peekable();
    while let Some(key) = segments.next() {
        if segments.peek().is_none() {
            target[key] = value.clone();
        } else {
            if !target[key].is_object() {
                target[key] = json!({});
            }
            target = &mut target[key];
        }
    }
}
pub(super) fn empty() -> Value {
    json!({"schemaVersion":1,"shared":{},"desktop":{},"mobile":{}})
}
fn project(document: &Value) -> Value {
    let mut projected = empty();
    for &(path, rule) in RULES {
        if let Some(value) = document.pointer(path) {
            if valid(value, rule) {
                set_path(&mut projected, path, value);
            }
        }
    }
    projected
}
pub(super) fn require_preferences(document: &Value) -> anyhow::Result<()> {
    anyhow::ensure!(
        *document == project(document),
        "Configuration contains fields outside private preference sync"
    );
    Ok(())
}

fn remove_path(root: &mut Value, path: &str) {
    if let Some((parent, key)) = path.rsplit_once('/') {
        if let Some(parent) = root.pointer_mut(parent).and_then(Value::as_object_mut) {
            parent.remove(key);
        }
    }
}

pub(super) fn desktop_differences(local: &Value, remote: &Value, base: &Value) -> Vec<Value> {
    let local = project(local);
    let base = project(base);
    RULES
        .iter()
        .filter(|(path, _)| path.starts_with("/desktop/"))
        .filter_map(|(path, _)| {
            let l = local.pointer(path);
            let r = remote.pointer(path);
            if l == r {
                return None;
            }
            let b = base.pointer(path);
            let choice = if l.is_none() && b.is_none() {
                Some("remote")
            } else if r.is_none() && b.is_none() {
                Some("local")
            } else if l == b {
                Some("remote")
            } else if r == b {
                Some("local")
            } else {
                None
            };
            Some(json!({"path":path,"local":l,"remote":r,"defaultChoice":choice}))
        })
        .collect()
}

/// Resolve only desktop preferences. The private cloud's phone block stays
/// at its current revision, and the full local snapshot retains all other data.
pub(super) fn merge_desktop(
    full: &Value,
    head: &Value,
    source: &Value,
    choices: &serde_json::Map<String, Value>,
) -> anyhow::Result<(Value, Value)> {
    require_preferences(head)?;
    require_preferences(source)?;
    let local = project(full);
    let mut next = head.clone();
    next["desktop"] = json!({});
    let mut restored = full.clone();
    let mut expected = 0;
    for &(path, _) in RULES
        .iter()
        .filter(|(path, _)| path.starts_with("/desktop/"))
    {
        let l = local.pointer(path);
        let r = source.pointer(path);
        let selected = if l == r {
            l
        } else {
            expected += 1;
            match choices.get(path).and_then(Value::as_str) {
                Some("local") => l,
                Some("remote") => r,
                _ => anyhow::bail!("Choose every preference difference before applying"),
            }
        };
        if let Some(value) = selected {
            set_path(&mut next, path, value);
            set_path(&mut restored, path, value);
        } else if l.is_some() {
            remove_path(&mut restored, path);
        }
    }
    anyhow::ensure!(choices.len() == expected, "The preference review changed");
    require_preferences(&next)?;
    Ok((restored, next))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_desktop_merge_preserves_local_secrets_and_current_phone_preferences() {
        let full = json!({"schemaVersion":1,"shared":{"agentProfiles":{"items":{"fixture":{"command":"local-only"}}}},"desktop":{"settings":{"terminal":{"fontSize":12,"cursorBlink":true,"fontFamily":"local-only"},"aiTextGeneration":{"customCommand":"local-only"}}},"mobile":{"dictation":{"providerBaseUrl":"local-only"}}});
        let head = json!({"schemaVersion":1,"shared":{},"desktop":{"settings":{"terminal":{"fontSize":20,"cursorBlink":true}}},"mobile":{"dictation":{"language":"ja"}}});
        let source = json!({"schemaVersion":1,"shared":{},"desktop":{"settings":{"terminal":{"fontSize":16}}},"mobile":{"dictation":{"language":"en"}}});
        let differences = desktop_differences(&full, &source, &head);
        assert_eq!(differences.len(), 2);
        assert!(!serde_json::to_string(&differences)
            .unwrap()
            .contains("local-only"));
        let choices = json!({"/desktop/settings/terminal/fontSize":"remote","/desktop/settings/terminal/cursorBlink":"remote"});
        let (restored, uploaded) =
            merge_desktop(&full, &head, &source, choices.as_object().unwrap()).unwrap();
        assert_eq!(
            restored["desktop"]["settings"]["terminal"],
            json!({"fontSize":16,"fontFamily":"local-only"})
        );
        assert_eq!(restored["shared"], full["shared"]);
        assert_eq!(restored["mobile"], full["mobile"]);
        assert_eq!(
            restored["desktop"]["settings"]["aiTextGeneration"],
            full["desktop"]["settings"]["aiTextGeneration"]
        );
        assert_eq!(uploaded["mobile"], head["mobile"]);
        assert_eq!(uploaded["desktop"], source["desktop"]);
        assert!(!serde_json::to_string(&uploaded)
            .unwrap()
            .contains("local-only"));
        assert!(merge_desktop(&full, &head, &source, &serde_json::Map::new()).is_err());
        let mut extra = choices.as_object().unwrap().clone();
        extra.insert("/shared/agentProfiles".into(), json!("remote"));
        assert!(merge_desktop(&full, &head, &source, &extra).is_err());
    }

    #[test]
    fn private_preference_boundary_refuses_unknown_and_secret_bearing_fields() {
        let safe = json!({"schemaVersion":1,"shared":{},"desktop":{"settings":{"terminal":{"fontSize":19.0,"cursorShape":"bar"}}},"mobile":{"dictation":{"language":null}}});
        assert!(require_preferences(&safe).is_ok());
        for (section, key, value) in [
            ("terminal", "fontFamily", json!("secret fixture")),
            ("terminal", "fontSize", json!("secret fixture")),
            ("terminal", "cursorShape", json!("unknown")),
            ("terminal", "fontSize", json!(201)),
            ("terminal", "fontSize", json!(0)),
            ("terminal", "lineHeight", json!(0.5)),
            ("terminal", "backgroundOpacity", json!(2)),
            ("terminal", "tuiScrollSensitivity", json!(11)),
            ("editor", "tabSize", json!(0)),
            ("editor", "autosaveDelaySeconds", json!(61)),
            ("aiTextGeneration", "customCommand", json!("secret fixture")),
            (
                "aiDictation",
                "remoteBaseUrl",
                json!("https://example.test"),
            ),
        ] {
            let mut bad = safe.clone();
            bad["desktop"]["settings"][section][key] = value;
            assert!(require_preferences(&bad).is_err());
        }
        let mut bad = safe.clone();
        bad["shared"]["agentProfiles"] = json!({"items":{}});
        assert!(require_preferences(&bad).is_err());
        let mut bad = safe;
        bad["mobile"]["dictation"]["providerBaseUrl"] = json!("secret fixture");
        assert!(require_preferences(&bad).is_err());
    }
}
