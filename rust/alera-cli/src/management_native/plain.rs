//! An ACP adapter already speaks the language of the Host. It goes the same way
//! as the other programs only so that a Worker can keep it running.
use super::{Outbox, Translator};
use alera_core::management_acp::ManagementProvider;
use serde_json::Value;

pub(super) struct Plain {
    arguments: Option<Vec<String>>,
}

impl Plain {
    pub(super) fn new(provider: ManagementProvider) -> Self {
        let arguments = provider.launch_preset().arguments;
        Self {
            arguments: Some(arguments.iter().map(|a| (*a).to_owned()).collect()),
        }
    }
}

impl Translator for Plain {
    fn client(&mut self, message: Value, out: &mut Outbox) {
        out.launch = self.arguments.take();
        out.to_agent.push(message);
    }

    fn agent(&mut self, message: Value, out: &mut Outbox) {
        out.to_client.push(message);
    }

    fn probe(&mut self) {}

    /// The Host sees the end of the stream, as it always did for adapters.
    fn ended(&mut self, _out: &mut Outbox) {}

    fn save(&self) -> Value {
        Value::Null
    }

    fn restored(&mut self) {
        self.arguments = None;
    }
}
