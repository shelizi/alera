//! Read-only history page parsing and bounded transcript retention.

use super::*;

const ORIGINAL_CONVERSATION_LIMIT: usize = 360;

/// Add older messages without rebuilding the measured layout of surviving
/// messages. An existing logical reading anchor follows the same message;
/// when the retained-window cap evicts that message, clamp to the last row.
pub(super) fn prepend_original_conversation(
    current: &mut Vec<OriginalConversationMessage>,
    list: &gpui::ListState,
    origin: &mut i64,
    mut older: Vec<OriginalConversationMessage>,
) -> usize {
    let count = older.len();
    if count == 0 {
        return 0;
    }
    let old_count = current.len();
    let old_anchor = list.logical_scroll_top();
    older.append(current);
    let combined_count = older.len();
    let dropped = combined_count.saturating_sub(ORIGINAL_CONVERSATION_LIMIT);
    older.truncate(ORIGINAL_CONVERSATION_LIMIT);
    *current = older;
    *origin = origin.saturating_sub(count as i64);
    list.splice(0..0, count);
    if dropped != 0 {
        list.splice(current.len()..combined_count, 0);
    }
    if old_count != 0 {
        let target_index = old_anchor.item_ix.saturating_add(count);
        let last = current.len().saturating_sub(1);
        list.scroll_to(gpui::ListOffset {
            item_ix: target_index.min(last),
            offset_in_item: if target_index <= last { old_anchor.offset_in_item } else { px(0.) },
        });
    }
    dropped
}

pub(super) fn parse_original_conversation_page(
    reply: &serde_json::Value,
    previous_before: Option<u64>,
) -> Result<(Vec<OriginalConversationMessage>, Option<u64>), &'static str> {
    if reply.get("source").and_then(serde_json::Value::as_str) != Some("nativeProvider")
        || reply.get("readOnly").and_then(serde_json::Value::as_bool) != Some(true)
    {
        return Err("Historical transcript is not a read-only native source");
    }
    let rows = reply
        .get("messages")
        .and_then(serde_json::Value::as_array)
        .ok_or("Missing native conversation messages")?;
    if rows.len() > 60 {
        return Err("Too many native conversation messages");
    }
    let mut messages = Vec::with_capacity(rows.len());
    for item in rows {
        let role = item
            .get("role")
            .and_then(serde_json::Value::as_str)
            .filter(|role| matches!(*role, "user" | "assistant"))
            .ok_or("Invalid historical message role")?;
        let text = item
            .get("text")
            .and_then(serde_json::Value::as_str)
            .filter(|text| text.chars().count() <= 8000)
            .ok_or("Invalid historical message content")?;
        let timestamp = item
            .get("timestamp")
            .and_then(serde_json::Value::as_str)
            .filter(|timestamp| timestamp.len() <= 64)
            .map(str::to_owned);
        messages.push(OriginalConversationMessage {
            role: role.to_owned(),
            text: text.to_owned(),
            timestamp,
        });
    }
    let before = if reply.get("hasMore").and_then(serde_json::Value::as_bool) == Some(true) {
        Some(
            reply
                .get("nextBefore")
                .and_then(serde_json::Value::as_u64)
                .filter(|next| *next > 0 && previous_before.is_none_or(|old| *next < old))
                .ok_or("Native conversation pagination cursor is stale")?,
        )
    } else {
        None
    };
    Ok((messages, before))
}

#[cfg(test)]
mod original_conversation_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_conversation_page_rejects_oversized_rows_and_nonadvancing_cursors() {
        let mut reply = json!({
            "source": "nativeProvider", "readOnly": true, "hasMore": true, "nextBefore": 3,
            "messages": [{ "role": "user", "text": "現".repeat(8000) }]
        });
        assert_eq!(parse_original_conversation_page(&reply, Some(4)).unwrap().1, Some(3));
        assert!(parse_original_conversation_page(&reply, Some(3)).is_err());
        reply["messages"][0]["text"] = json!("現".repeat(8001));
        assert!(parse_original_conversation_page(&reply, None).is_err());
        reply["messages"] = json!(vec![json!({ "role": "assistant", "text": "" }); 61]);
        assert!(parse_original_conversation_page(&reply, None).is_err());
        reply["messages"].as_array_mut().unwrap().pop();
        assert_eq!(parse_original_conversation_page(&reply, None).unwrap().0.len(), 60);
        reply["readOnly"] = json!(false);
        assert!(parse_original_conversation_page(&reply, None).is_err());
    }

    fn conversation_messages(range: std::ops::Range<i32>) -> Vec<OriginalConversationMessage> {
        range.map(|index| OriginalConversationMessage {
            role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
            text: index.to_string(),
            timestamp: None,
        }).collect()
    }

    #[test]
    fn prepend_preserves_exact_reading_anchor_and_retained_message_identity() {
        let mut messages = conversation_messages(0..300);
        let list = gpui::ListState::new(messages.len(), gpui::ListAlignment::Top, px(64.0));
        let mut origin = 0;
        list.scroll_to(gpui::ListOffset { item_ix: 18, offset_in_item: px(12.) });
        assert_eq!(prepend_original_conversation(&mut messages, &list, &mut origin, conversation_messages(-60..0)), 0);
        assert_eq!(messages.len(), 360);
        assert_eq!(list.item_count(), 360);
        assert_eq!(origin, -60);
        assert_eq!(list.logical_scroll_top().item_ix, 78);
        assert_eq!(list.logical_scroll_top().offset_in_item, px(12.));
        assert_eq!(messages[78].text, "18");
        assert_eq!(origin + 78, 18);
        assert_eq!(messages.first().unwrap().text, "-60");
        assert_eq!(messages.last().unwrap().text, "299");
        assert_eq!(prepend_original_conversation(&mut messages, &list, &mut origin, Vec::new()), 0);
        assert_eq!(list.logical_scroll_top().item_ix, 78);
    }

    #[test]
    fn prepend_cap_clamps_evicted_anchor_and_retains_contiguous_older_window() {
        let mut messages = conversation_messages(0..360);
        let list = gpui::ListState::new(messages.len(), gpui::ListAlignment::Top, px(64.));
        let mut origin = 0;
        list.scroll_to(gpui::ListOffset { item_ix: 350, offset_in_item: px(14.) });
        assert_eq!(prepend_original_conversation(&mut messages, &list, &mut origin, conversation_messages(-60..0)), 60);
        assert_eq!(messages.len(), 360);
        assert_eq!(list.item_count(), 360);
        assert_eq!(list.logical_scroll_top().item_ix, 359);
        assert_eq!(list.logical_scroll_top().offset_in_item, px(0.));
        assert_eq!(messages[359].text, "299");
        assert_eq!(origin + 359, 299);
        // An empty initial provider page can still advance its cursor.
        let mut empty = Vec::new();
        let empty_list = gpui::ListState::new(0, gpui::ListAlignment::Top, px(64.));
        let mut empty_origin = 0;
        assert_eq!(prepend_original_conversation(&mut empty, &empty_list, &mut empty_origin, conversation_messages(-2..0)), 0);
        assert_eq!(empty_list.item_count(), 2);
        assert_eq!(empty[0].text, "-2");
    }

    #[test]
    fn native_conversation_read_requires_read_only_source_and_text() {
        let good = json!({"source":"nativeProvider","readOnly":true,"hasMore":true,
        "nextBefore":250,"messages":[
            {"role":"user","text":"question"},
            {"role":"assistant","text":"answer","timestamp":"2026-11-22T01:00:00Z"}
        ]});
        let (messages, next) = parse_original_conversation_page(&good, Some(400)).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].text, "answer");
        assert_eq!(next, Some(250));
        let empty_tool_page = json!({"source":"nativeProvider","readOnly":true,
            "hasMore":true,"nextBefore":300,"messages":[]});
        let (empty, cursor) =
            parse_original_conversation_page(&empty_tool_page, Some(400)).unwrap();
        assert!(empty.is_empty());
        assert_eq!(
            cursor,
            Some(300),
            "tool-only latest page must still permit older original dialogue"
        );
        let mut invalid = good;
        invalid["nextBefore"] = json!(500);
        assert!(parse_original_conversation_page(&invalid, Some(400)).is_err());
        invalid["nextBefore"] = json!(250);
        invalid["messages"][0]["role"] = json!("tool");
        assert!(parse_original_conversation_page(&invalid, Some(400)).is_err());
        invalid["messages"][0]["role"] = json!("user");
        invalid["source"] = json!("untrusted");
        assert!(parse_original_conversation_page(&invalid, Some(400)).is_err());
    }
}
