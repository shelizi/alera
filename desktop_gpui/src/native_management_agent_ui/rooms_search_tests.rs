use super::rooms_search::{apply_room_search_fuzzy_result, room_search_fuzzy_from_host};
use alera_gpui_desktop::{management_room_search::RoomQuery, management_rooms::RoomState};
use serde_json::json;

#[test]
fn room_search_reads_and_updates_the_host_fuzzy_preference() {
    let mut state =
        Some(RoomState::read(&json!({"room":{"workers":[],"fuzzySearch":true}})).unwrap());
    let mut query = RoomQuery::default();
    query.fuzzy = room_search_fuzzy_from_host(state.as_ref());
    assert!(query.fuzzy);

    apply_room_search_fuzzy_result(&mut state, &mut query, false, false);
    assert!(query.fuzzy && state.as_ref().unwrap().fuzzy_search);

    apply_room_search_fuzzy_result(&mut state, &mut query, false, true);
    assert!(!query.fuzzy && !state.as_ref().unwrap().fuzzy_search);
}
