//! The picture of a Mermaid block of a chat, for apps that do not draw.
use super::room_requests::parse;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::chat_diagram::{self, Failure};
use serde::Deserialize;
use serde_json::{json, Value};
use std::future::Future;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    source: String,
    theme: Option<String>,
}

impl ServerActor {
    /// Checks who asks. A child process draws beside the Host.
    pub(super) async fn chat_diagram(
        &self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<impl Future<Output = HostResult<Value>> + Send + 'static> {
        if request_type.starts_with("mobile.") {
            self.admit_mobile_management(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let request: Request = parse(payload)?;
        Ok(async move {
            let drawn = tokio::task::spawn_blocking(move || {
                let theme = request.theme.as_deref().unwrap_or("dark");
                std::env::current_exe()
                    .map_err(|_| Failure::Failed)
                    .and_then(|alera| chat_diagram::draw(&alera, &request.source, theme))
            })
            .await
            .map_err(|_| HostError::state("The diagram could not be drawn."))?;
            Ok(answer(drawn))
        })
    }
}

/// A diagram that cannot be drawn is an answer, not an error: the app keeps it
/// and shows the source.
fn answer(drawn: chat_diagram::Outcome) -> Value {
    match drawn {
        Ok(drawing) => json!(*drawing),
        Err(reason) => json!({ "reason": reason }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn apps_get_the_picture_or_the_reason() {
        let drawing = chat_diagram::Drawing {
            svg: "<svg/>".to_owned(),
            width: 2.0,
            height: 1.0,
        };
        assert_eq!(
            answer(Ok(Arc::new(drawing))),
            json!({"svg": "<svg/>", "width": 2.0, "height": 1.0})
        );
        assert_eq!(
            answer(Err(Failure::TooLarge)),
            json!({"reason": "tooLarge"})
        );
    }
}
