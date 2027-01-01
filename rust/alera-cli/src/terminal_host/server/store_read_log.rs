//! Writes down now and then how often the large lists of the runtime store
//! were read, which tells what still costs after a change.
use super::ServerActor;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(300);

impl ServerActor {
    pub(super) fn log_store_reads(&self) {
        let Some(counts) = self.runtime_store.take_read_counts(EVERY) else {
            return;
        };
        for count in counts {
            tracing::info!(
                query = count.name,
                reads = count.reads,
                bytes = count.bytes,
                "runtime store reads"
            );
        }
    }
}
