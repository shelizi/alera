use super::*;

impl Session {
    /// Capture the exact admitted completion and bytes in a test without
    /// launching an external PTY or fabricating its correlation identifiers.
    pub fn capture_test_write_receipts(
        &mut self,
    ) -> Box<dyn FnMut() -> Option<(PtyWriteCompletion, Vec<u8>, Vec<u8>)>> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(super::INPUT_QUEUE_CAPACITY);
        self.input_tx = Some(sender);
        Box::new(move || {
            receiver.try_recv().ok().map(|write| {
                (
                    write.completion,
                    write.bytes,
                    write
                        .deferred
                        .map(|deferred| deferred.bytes)
                        .unwrap_or_default(),
                )
            })
        })
    }

    /// Capture actual queue admission without starting an external process.
    pub fn capture_test_input(&mut self) -> Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(super::INPUT_QUEUE_CAPACITY);
        self.input_tx = Some(sender);
        Box::new(move || {
            receiver.try_recv().ok().map(|write| {
                (
                    write.bytes,
                    write
                        .deferred
                        .map(|deferred| deferred.bytes)
                        .unwrap_or_default(),
                )
            })
        })
    }

    /// In-memory running session without a PTY, for driver/viewport tests:
    /// `resize` tracks dims (no master to apply them to) and no I/O works.
    pub fn driver_test_stub(id: &str, cols: u16, rows: u16) -> Session {
        Session {
            other_input: false,
            #[cfg(unix)]
            child_reaper: Arc::default(),
            instance_id: next_session_instance_id(),
            initial_agent_prompt_delivered: false,
            id: id.to_string(),
            workspace_id: "workspace".to_string(),
            tab_id: format!("tab-{id}"),
            verified_history_provider: None,
            recovered: false,
            agent_identity: Default::default(),
            shell_family: None,
            working_directory: ".".to_string(),
            clients: HashSet::new(),
            view_leases: HashMap::new(),
            unscoped_clients: HashSet::new(),
            moved_workspace_fence: HashSet::new(),
            driver: SessionDriver::Idle,
            desktop_dims: None,
            current_dims: (cols, rows),
            output_paused_clients: HashSet::new(),
            output_resync_pending_clients: HashSet::new(),
            delivered_output_cursors: HashMap::new(),
            output_age: Default::default(),
            stale_output_clients: HashSet::new(),
            buffer: ScrollbackBuffer::new(1024, &[]),
            running: true,
            exit_code: None,
            ended_at: None,
            shell: None,
            master: None,
            input_tx: None,
            killer: None,
            #[cfg(windows)]
            process_job: None,
            #[cfg(windows)]
            worker_process: None,
            #[cfg(windows)]
            conpty_startup_cursor_query: StartupCursorQuery::answered(),
            terminated: false,
            checkpoint_gen: 0,
            checkpoint_armed: false,
            last_queued_checkpoint: None,
            portable_history: None,
            portable_prepare: None,
            portable_geometry_revision: 0,
            output_batch: Vec::new(),
            output_batch_gen: 0,
            output_batch_armed: false,
            durable_output_batch: Vec::new(),
            durable_output_batch_gen: 0,
            durable_output_batch_armed: false,
            durable_output_batch_sequence: 0,
            output_stream_bytes: 0,
            title_tracker: TerminalTitleTracker::default(),
            mode_tracker: TerminalModeTracker::default(),
        }
    }
}
