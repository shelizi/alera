use super::*;

impl Session {
    /// Rebuild a non-running session from a persisted checkpoint, or `None` if
    /// there is no usable checkpoint.
    pub async fn restore_exited(
        session_id: String,
        workspace_id: String,
        tab_id: String,
        history: &TerminalHostHistoryRepository,
        max_bytes: usize,
    ) -> Option<Session> {
        let checkpoint = match history.read_for_restore(&session_id, max_bytes).await {
            Ok(Some(checkpoint)) => checkpoint,
            _ => return None,
        };
        let (exit_code, ended_at) = if checkpoint.ended_at.is_none() {
            (Some(-1), None)
        } else {
            (Some(checkpoint.exit_code.unwrap_or(0)), checkpoint.ended_at)
        };
        let mut title_tracker = TerminalTitleTracker::default();
        let (first, second) = checkpoint.buffer.as_slices();
        title_tracker.seed(first);
        if !second.is_empty() {
            title_tracker.seed(second);
        }
        let output_stream_bytes = checkpoint
            .output_stream_bytes
            .max(checkpoint.buffer.len() as u64);
        let mut mode_tracker = TerminalModeTracker::default();
        let seed_start = output_stream_bytes.saturating_sub((first.len() + second.len()) as u64);
        mode_tracker.feed(seed_start, first);
        if !second.is_empty() {
            mode_tracker.feed(seed_start.saturating_add(first.len() as u64), second);
        }
        let buffer = ScrollbackBuffer::from_owned(max_bytes, checkpoint.buffer);
        Some(Session {
            other_input: false,
            #[cfg(unix)]
            child_reaper: Arc::default(),
            instance_id: next_session_instance_id(),
            initial_agent_prompt_delivered: false,
            id: session_id,
            workspace_id,
            tab_id,
            verified_history_provider: None,
            recovered: false,
            agent_identity: Default::default(),
            shell_family: None,
            working_directory: checkpoint.working_directory,
            clients: HashSet::new(),
            view_leases: HashMap::new(),
            unscoped_clients: HashSet::new(),
            moved_workspace_fence: HashSet::new(),
            driver: SessionDriver::Idle,
            desktop_dims: None,
            current_dims: (80, 24),
            output_paused_clients: HashSet::new(),
            output_resync_pending_clients: HashSet::new(),
            delivered_output_cursors: HashMap::new(),
            output_age: Default::default(),
            stale_output_clients: HashSet::new(),
            buffer,
            running: false,
            exit_code,
            ended_at,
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
            output_stream_bytes,
            title_tracker,
            mode_tracker,
        })
    }
}
