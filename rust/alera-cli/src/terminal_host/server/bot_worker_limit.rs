//! How many Agents a Bot may have at work at the same time, and the question
//! before one starts on a computer that is short of memory.
use super::room_requests::parse;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::runtime::BotWorkerLimit;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

const GB: u64 = 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Limit {
    /// Null is no limit, so it must not be missing.
    #[serde(deserialize_with = "present")]
    limit: BotWorkerLimit,
}

fn present<'de, D: Deserializer<'de>>(value: D) -> Result<BotWorkerLimit, D::Error> {
    Option::deserialize(value)
}

/// In bytes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Memory {
    pub available: u64,
    pub total: u64,
}

impl Memory {
    #[cfg(not(test))]
    fn now() -> Self {
        use sysinfo::{MemoryRefreshKind, System};
        let mut system = System::new();
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        Self {
            available: system.available_memory(),
            total: system.total_memory(),
        }
    }

    /// An Agent with its tools takes about 1 GB, and a build or a test it
    /// starts takes several more. A tenth of the memory stays free, but no
    /// less than 2 GB and no more than 6 GB.
    pub(super) fn is_low(self) -> bool {
        self.total > 0 && self.available < (self.total / 10).clamp(2 * GB, 6 * GB)
    }
}

impl ServerActor {
    pub(super) async fn set_bot_worker_limit(&self, payload: &Value) -> HostResult<Value> {
        let request: Limit = parse(payload)?;
        self.runtime_store
            .set_bot_worker_limit(request.limit)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.notice_room(None);
        for bot in self.bots().await?.bots {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":bot.id})));
        }
        Ok(json!({"saved":true}))
    }

    fn memory(&self) -> Memory {
        #[cfg(test)]
        return self.rooms.memory.unwrap_or(Memory {
            available: 64 * GB,
            total: 64 * GB,
        });
        #[cfg(not(test))]
        Memory::now()
    }

    /// The user decides, not the Bot, so it is told to ask.
    pub(super) fn refuse_low_memory(&self) -> HostResult<()> {
        let memory = self.memory();
        if !memory.is_low() {
            return Ok(());
        }
        let gb = |bytes: u64| bytes as f64 / GB as f64;
        Err(HostError::state(format!(
            "This computer is short of memory: {:.1} GB of {:.0} GB are free. No worker was started, because another Agent could slow everything down or make programs fail. Tell the user how much is free and ask, such as with alera.ask_user, whether to start it anyway or to wait until other work is done. Only after the user said yes, call alera.propose_worker again with the same values and despiteLowMemory true.",
            gb(memory.available),
            gb(memory.total),
        )))
    }
}

#[cfg(test)]
#[path = "bot_worker_limit_tests.rs"]
mod bot_worker_limit_tests;
