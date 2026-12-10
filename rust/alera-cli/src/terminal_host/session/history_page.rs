//! Bounded backwards traversal of one exact retained PTY recording.
//! Pages are raw bytes, NOT independently replayable terminal checkpoints.
//! The caller must have a current attachment to the same session.
use super::*;
use serde::{Deserialize, Serialize};

const MAX_PAGE_BYTES: u64 = 128 * 1024;
const DEFAULT_PAGE_BYTES: u64 = 64 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryWindow {
    instance_id: u64,
    start_cursor: u64,
    end_cursor: u64,
    cols: u16,
    rows: u16,
}

impl Session {
    /// An explicit paged attachment avoids encoding the full recording.
    pub(in crate::terminal_host) fn mobile_paged_attachment_payload(
        &self,
        client_id: u64,
        restore_bytes: usize,
    ) -> HostResult<Value> {
        let page = self.mobile_history_page(
            client_id,
            restore_bytes,
            &json!({
                "sessionId": self.id, "workspaceId": self.workspace_id, "tabId": self.tab_id,
            }),
        )?;
        let mut payload = self.attachment_metadata(false);
        payload["snapshotMode"] = json!("pagedRawV1");
        payload["historyPage"] = page;
        Ok(payload)
    }

    /// This reads the live ring without cloning or pinning an entire snapshot.
    /// If an earlier portion expires, fail instead of returning a shorter or
    /// different history. A client can explicitly establish a fresh window.
    pub(in crate::terminal_host) fn mobile_history_page(
        &self,
        client_id: u64,
        restore_bytes: usize,
        payload: &Value,
    ) -> HostResult<Value> {
        if !self.clients.contains(&client_id)
            || payload.get("sessionId").and_then(Value::as_str) != Some(self.id.as_str())
            || payload.get("workspaceId").and_then(Value::as_str)
                != Some(self.workspace_id.as_str())
            || payload.get("tabId").and_then(Value::as_str) != Some(self.tab_id.as_str())
        {
            return Err(HostError::state(
                "Terminal history attachment is unavailable",
            ));
        }
        let limit = match payload.get("limitBytes") {
            None => DEFAULT_PAGE_BYTES,
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=MAX_PAGE_BYTES).contains(n))
                .ok_or_else(|| HostError::format("Invalid terminal history page size"))?,
        };
        let (base, end) = self.output_stream_range();
        if end == u64::MAX {
            return Err(HostError::state("Terminal history cursor is exhausted"));
        }
        let (a, b) = self.buffer.tail_slices(restore_bytes);
        let available_start = end - (a.len() + b.len()) as u64;
        let (cols, rows) = self.current_dims;
        let current = HistoryWindow {
            instance_id: self.instance_id,
            start_cursor: available_start,
            end_cursor: end,
            cols,
            rows,
        };
        let (window, before) = match (payload.get("window"), payload.get("beforeCursor")) {
            (None, None) => (current.clone(), end),
            (Some(window), Some(before)) => {
                let window: HistoryWindow = serde_json::from_value(window.clone())
                    .map_err(|_| HostError::format("Invalid terminal history window"))?;
                let before = before
                    .as_u64()
                    .ok_or_else(|| HostError::format("Invalid terminal history cursor"))?;
                if window.instance_id != current.instance_id
                    || (window.cols, window.rows) != (cols, rows)
                    || window.start_cursor < available_start
                    || window.start_cursor > window.end_cursor
                    || window.end_cursor > end
                    || before < window.start_cursor
                    || before > window.end_cursor
                {
                    return Err(HostError::state("Terminal history window expired"));
                }
                (window, before)
            }
            _ => {
                return Err(HostError::format(
                    "Terminal history window and cursor must be supplied together",
                ))
            }
        };
        let start = before.saturating_sub(limit).max(window.start_cursor);
        let (first, second) = self
            .buffer
            .range_slices((start - base) as usize, (before - base) as usize);
        Ok(json!({
            "sessionId": self.id,
            "workspaceId": self.workspace_id,
            "tabId": self.tab_id,
            "window": window,
            "startCursor": start,
            "endCursor": before,
            "hasEarlier": start > window.start_cursor,
            "encoding": "rawPtyBytes",
            "dataBase64": encode_byte_slices(first, second),
        }))
    }
}
