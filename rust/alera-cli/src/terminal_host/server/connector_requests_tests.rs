use super::*;
use crate::terminal_host::connectors::SecretStore;
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::sync::mpsc::unbounded_channel;

#[derive(Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl SecretStore for Memory {
    fn load(&self, name: &str) -> Result<Option<String>, ()> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }

    fn save(&self, name: &str, value: &str) -> Result<(), ()> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), ()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

async fn connectors() -> (tempfile::TempDir, Connectors, Arc<Memory>) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let secrets = Arc::new(Memory::default());
    let (inbox, _commands) = unbounded_channel();
    let connectors = Connectors {
        store,
        secrets: secrets.clone(),
        slack: SlackClient::new(SlackEndpoints::default()).unwrap(),
        inbox,
    };
    (dir, connectors, secrets)
}

fn settings(id: Option<&str>, enabled: bool, channel: &str) -> Value {
    let mut value = json!({"kind":"slack","name":"Slack","enabled":enabled,
        "projects":["project"],
        "config":{"channelId":channel,"dotMemberId":"U0FIXTURE"}});
    if let Some(id) = id {
        value["connectorId"] = json!(id);
    }
    value
}

#[tokio::test]
async fn a_secret_goes_in_and_never_comes_out() {
    let (_dir, connectors, secrets) = connectors().await;
    // Not before there is a token.
    assert!(connectors
        .call("connector.set", settings(None, true, "C0FIXTURE"))
        .await
        .is_err());
    let view = connectors
        .call("connector.set", settings(None, false, "C0FIXTURE"))
        .await
        .unwrap();
    let id = view["connectors"][0]["id"].as_str().unwrap().to_owned();
    let secret = |part: &str, value: &str| json!({"connectorId":id,"secret":part,"value":value});
    let token = "xoxp-fixture-not-a-real-token";
    let hook = "https://hooks.slack.com/services/T0/B0/fixture";
    for (part, wrong) in [
        ("userToken", "xoxb-fixture-of-another-kind"),
        ("webhook", "https://example.com/services/fixture"),
    ] {
        let error = connectors
            .call("connector.setSecret", secret(part, wrong))
            .await
            .unwrap_err();
        assert!(!error.to_string().contains(wrong));
    }
    connectors
        .call("connector.setSecret", secret("userToken", token))
        .await
        .unwrap();
    connectors
        .call("connector.setSecret", secret("webhook", hook))
        .await
        .unwrap();
    let view = connectors
        .call("connector.set", settings(Some(&id), true, "C0FIXTURE"))
        .await
        .unwrap();
    assert_eq!(view["connectors"][0]["hasUserToken"], true);
    assert_eq!(view["connectors"][0]["hasWebhook"], true);
    let shown = view.to_string();
    assert!(!shown.contains(token) && !shown.contains(hook));

    let removed = connectors
        .call("connector.setSecret", secret("userToken", ""))
        .await
        .unwrap();
    assert_eq!(removed["connectors"][0]["enabled"], false);
    assert_eq!(secrets.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn no_request_takes_a_channel_name_words_or_unknown_fields() {
    let (_dir, connectors, _secrets) = connectors().await;
    assert!(connectors
        .call("connector.set", settings(None, false, "#general"))
        .await
        .is_err());
    let mut extra = settings(None, false, "C0FIXTURE");
    extra["text"] = json!("anything");
    assert!(connectors.call("connector.set", extra).await.is_err());
    let words = json!({"connectorId":"con","channel":"C1","text":"x"});
    assert!(connectors.call("connector.test", words).await.is_err());
}
