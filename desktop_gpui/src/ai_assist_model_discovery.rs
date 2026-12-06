//! Draft-scoped AI Assist model discovery state. No subprocesses or Host
//! writes in this module. One worker at a time; obsolete replies are discarded.
use std::io;

const PAGE_SIZE: usize = 12;
const MAX_MODELS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryRequest {
    pub ticket: u64,
    pub agent: String,
}

#[derive(Debug, Default)]
pub struct AiAssistModelDiscovery {
    epoch: u64,
    in_flight: Option<DiscoveryRequest>,
    models: Vec<String>,
    page: usize,
    status: String,
}

impl AiAssistModelDiscovery {
    pub fn busy(&self) -> bool { self.in_flight.is_some() }
    pub fn status(&self) -> &str { &self.status }
    pub fn count(&self) -> usize { self.models.len() }
    pub fn page(&self) -> usize { self.page }
    pub fn pages(&self) -> usize { self.models.len().div_ceil(PAGE_SIZE) }
    pub fn contains(&self, model: &str) -> bool { self.models.iter().any(|id|id==model) }
    pub fn visible(&self) -> &[String] {
        let first = self.page * PAGE_SIZE;
        &self.models[first..(first+PAGE_SIZE).min(self.models.len())]
    }

    /// Draft closed, saved, or provider changed. Do not admit a second worker
    /// while an older process is still finishing, even if its result is stale.
    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.models.clear();
        self.page=0;
        self.status=if self.busy() {"Finishing previous model discovery…".into()} else {String::new()};
    }

    pub fn begin(&mut self, agent: String) -> Option<DiscoveryRequest> {
        if self.busy() { return None; }
        self.invalidate();
        let request=DiscoveryRequest{ticket:self.epoch,agent};
        self.status="Discovering models from the installed CLI…".into();
        self.in_flight=Some(request.clone());
        Some(request)
    }

    pub fn finish(&mut self, request: &DiscoveryRequest, result: io::Result<Vec<String>>) -> bool {
        if self.in_flight.as_ref()!=Some(request) { return false; }
        self.in_flight=None;
        if request.ticket!=self.epoch {
            self.status.clear();
            return false;
        }
        match result {
            Ok(models) => {
                self.models=models.into_iter().filter(|id| valid_model_id(id)).take(MAX_MODELS).collect();
                self.status=if self.models.is_empty() {
                    "No supported model IDs found. Enter an exact ID or keep the provider default.".into()
                } else {
                    format!("{} locally detected model(s) · choose one or enter an exact ID",self.models.len())
                };
            }
            Err(error) => {
                self.status=format!("Model discovery unavailable: {error}. Enter an exact ID or keep the default.");
            }
        }
        true
    }

    pub fn turn_page(&mut self, delta: i8) {
        self.page=match delta {
            -1 => self.page.saturating_sub(1),
            1 => (self.page+1).min(self.pages().saturating_sub(1)),
            _ => self.page,
        };
    }
}

fn valid_model_id(value: &str) -> bool {
    !value.is_empty() && value.len()<=128 && !value.starts_with('-')
        && value.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'|b'/'|b':'|b'+'|b'@'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_assist_discovery_discards_provider_or_draft_stale_reply_and_serializes_workers() {
        let mut state=AiAssistModelDiscovery::default();
        let codex=state.begin("codex".into()).unwrap();
        state.invalidate();
        assert!(state.busy() && state.begin("pi".into()).is_none());
        assert!(!state.finish(&codex,Ok(vec!["old-model".into()])));
        assert!(!state.busy() && state.visible().is_empty());
        let pi=state.begin("pi".into()).unwrap();
        assert!(!state.finish(&codex,Ok(vec!["stale".into()])));
        assert!(state.busy());
        assert!(state.finish(&pi,Ok(vec!["pi/new-model".into()])));
        assert_eq!(state.visible(),["pi/new-model"]);
        state.invalidate();
        assert!(state.visible().is_empty() && state.status().is_empty());
    }

    #[test]
    fn ai_assist_discovery_bounds_model_ids_pages_and_errors() {
        let mut state=AiAssistModelDiscovery::default();
        let request=state.begin("opencode".into()).unwrap();
        let models=(0..180).map(|i|format!("provider/model-{i}")).chain(["--unsafe".into(),"bad model".into(),"x".repeat(129)]).collect();
        assert!(state.finish(&request,Ok(models)));
        assert_eq!(state.count(),128);
        assert_eq!(state.visible().len(),12);
        for _ in 0..40 {state.turn_page(1);}
        assert_eq!(state.page(),10);
        assert_eq!(state.visible().len(),8);
        state.invalidate();
        assert!(state.visible().is_empty());
        let request=state.begin("fx".into()).unwrap();
        assert!(state.finish(&request,Ok(vec!["--unsafe".into(),"bad model".into(),"x".repeat(129),"a/b@c".into()])));
        assert_eq!(state.visible(),["a/b@c"]);
        let request=state.begin("fx".into()).unwrap();
        assert!(state.finish(&request,Err(io::Error::new(io::ErrorKind::TimedOut,"fixture timeout"))));
        assert!(state.visible().is_empty() && state.status().contains("fixture timeout"));
    }
}
