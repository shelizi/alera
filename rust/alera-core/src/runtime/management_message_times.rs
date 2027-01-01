//! The time of messages that were saved before the Host told it. Only one
//! source is certain: a message that came from the group chat has the ID of the
//! room message, which holds when it was written. Others stay without a time.
use super::RuntimeStore;
use anyhow::Result;
use serde_json::{json, Value};

impl RuntimeStore {
    /// `items` are stored events as a history page lists them. Nothing is
    /// written, so reading them again gives the same times.
    pub(super) async fn date_room_prompts(&self, items: &mut [Value]) -> Result<()> {
        for item in items {
            let event = &item["event"];
            if event["kind"] != "userPrompt"
                || event["origin"] != "room"
                || event.get("at").is_some()
            {
                continue;
            }
            let Some(message) = event["message"].as_str() else {
                continue;
            };
            let at: Option<Option<i64>> = sqlx::query_scalar(
                "SELECT CAST(strftime('%s',createdAt) AS INTEGER)*1000 FROM roomMessages WHERE id=?",
            )
            .bind(message)
            .fetch_optional(self.pool())
            .await?;
            if let Some(at) = at.flatten() {
                item["event"]["at"] = json!(at);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_room_prompts_with_a_room_message_get_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        sqlx::query("INSERT INTO roomMessages(id,author,authorName,text,createdAt) VALUES('m','user','You','Hi','2026-12-25T00:00:00Z')")
            .execute(store.pool())
            .await
            .unwrap();
        let prompt = |message: &str| json!({"event":{"kind":"userPrompt","origin":"room","message":message}});
        let mut items = vec![
            prompt("m"),
            prompt("gone"),
            json!({"event":{"kind":"userPrompt","text":"typed here"}}),
            json!({"event":{"kind":"userPrompt","origin":"room","message":"m","at":5}}),
        ];
        store.date_room_prompts(&mut items).await.unwrap();
        assert_eq!(items[0]["event"]["at"], 1_798_156_800_000_i64);
        assert!(items[1]["event"].get("at").is_none());
        assert!(items[2]["event"].get("at").is_none());
        assert_eq!(items[3]["event"]["at"], 5);
    }
}
