//! The picture of a Mermaid block of a chat, for apps that do not draw.
use super::room_requests::parse;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::chat_diagram::{self, Failure};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    source: String,
    theme: Option<String>,
}

/// Diagrams have a line of their own: waiting for one of them takes no place
/// among the few deferred requests that every other request shares.
struct Line {
    places: Arc<Semaphore>,
    drawing: Arc<Semaphore>,
}

struct Place {
    _place: OwnedSemaphorePermit,
    drawing: Arc<Semaphore>,
}

impl Line {
    fn new(drawing: usize, waiting: usize) -> Self {
        Self {
            places: Arc::new(Semaphore::new(drawing + waiting)),
            drawing: Arc::new(Semaphore::new(drawing)),
        }
    }

    /// `None` when enough of them wait already.
    fn enter(&self) -> Option<Place> {
        Some(Place {
            _place: self.places.clone().try_acquire_owned().ok()?,
            drawing: self.drawing.clone(),
        })
    }
}

impl Place {
    async fn turn(&self) -> Option<OwnedSemaphorePermit> {
        self.drawing.clone().acquire_owned().await.ok()
    }
}

/// Two are drawn at once, and two messages full of them may wait.
static LINE: LazyLock<Line> = LazyLock::new(|| Line::new(2, 16));

impl ServerActor {
    /// Checks who asks. A child process draws beside the Host, and the answer
    /// is sent when it is this request's turn.
    pub(super) async fn start_chat_diagram(
        &self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        if request_type.starts_with("mobile.") {
            self.admit_mobile_management(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let request: Request = parse(payload)?;
        let place = LINE
            .enter()
            .ok_or_else(|| HostError::state("Too many diagrams are waiting. Try again shortly."))?;
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let _turn = place.turn().await;
            let drawn = tokio::task::spawn_blocking(move || {
                let theme = request.theme.as_deref().unwrap_or("dark");
                std::env::current_exe()
                    .map_err(|_| Failure::Failed)
                    .and_then(|alera| chat_diagram::draw(&alera, &request.source, theme))
            })
            .await;
            let result = drawn
                .map(answer)
                .map_err(|_| HostError::state("The diagram could not be drawn."));
            let _ = inbox.send(ServerCommand::DeferredRequestFinished {
                client_id,
                request_id,
                result,
            });
        });
        Ok(())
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

    #[tokio::test]
    async fn the_line_of_diagrams_is_bounded() {
        let line = Line::new(1, 1);
        let first = line.enter().unwrap();
        let second = line.enter().unwrap();
        assert!(line.enter().is_none());
        let turn = first.turn().await;
        assert_eq!(line.drawing.available_permits(), 0);
        drop((turn, first));
        assert!(line.enter().is_some() && second.turn().await.is_some());
    }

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
