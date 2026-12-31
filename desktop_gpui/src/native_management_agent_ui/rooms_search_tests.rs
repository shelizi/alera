use super::rooms_search::{
    apply_room_search_fuzzy_result, room_search_fuzzy_from_host, RoomSearch,
};
use alera_gpui_desktop::{
    management_room_search::RoomQuery,
    management_rooms::{RoomPage, RoomState},
    native_i18n::{management_tr, UiLocale},
};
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

#[test]
fn a_search_that_did_not_reach_older_messages_says_so() {
    let page = |more: bool, limited: bool| {
        let mut page = json!({"messages":[],"assignments":[],"hasMore":more,
            "searchLimited":limited});
        if more {
            page["searchSnapshot"] = json!(41);
            // Larger than 32 bits.
            page["nextSearchOffset"] = json!(2_199_023_255_553_u64);
        }
        RoomPage::read(&page)
    };
    let mut search = RoomSearch::default();
    search.take(page(true, true), false);
    assert_eq!(search.nothing(), "Nothing was found so far.");
    assert_eq!(
        search.note(),
        Some("Older messages have not been searched yet.")
    );
    assert_eq!(search.older(), Some("Search Older Messages"));
    assert_eq!(search.query.search_snapshot, Some(41));
    assert_eq!(search.query.search_offset, Some(2_199_023_255_553));
    for text in [
        search.nothing(),
        search.note().unwrap(),
        search.older().unwrap(),
    ] {
        assert_ne!(management_tr(UiLocale::TraditionalChinese, text), text);
    }

    // Trying again goes on from the same place.
    search.take(None, true);
    assert_eq!(search.older(), Some("Search Older Messages"));
    assert_eq!(search.query.search_snapshot, Some(41));

    search.take(page(false, false), true);
    assert_eq!(search.nothing(), "Nothing was found.");
    assert_eq!((search.note(), search.older()), (None, None));

    // An older Host stops for good.
    search.take(page(false, true), false);
    assert!(search
        .note()
        .unwrap()
        .starts_with("Search results are limited"));
    assert_eq!(search.older(), None);
    search.take(None, false);
    assert_eq!((search.note(), search.older()), (None, None));
}
