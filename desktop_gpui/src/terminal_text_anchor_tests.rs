use super::*;

/// Drags over `word`, which stands on one visible row, as the mouse does.
fn drag_over(screen: &VtScreen, word: &str) -> TextAnchor {
    let (row, column) = place_of(screen, word).expect("the word is visible");
    let mut anchor = TextAnchor::at_cell(screen, row, column, false).unwrap();
    assert!(anchor.extend(screen, row, column + word.len() as u16 - 1));
    anchor
}

fn place_of(screen: &VtScreen, word: &str) -> Option<(usize, u16)> {
    screen.styled_rows().iter().enumerate()
        .find_map(|(row, line)| line.text.find(word).map(|column| (row, column as u16)))
}

/// The highlight covers exactly the word, wherever it stands now.
fn assert_marks(anchor: &TextAnchor, screen: &VtScreen, word: &str) {
    assert!(anchor.follow(screen, false), "the selection of {word} is gone");
    let place = place_of(screen, word);
    for row in 0..usize::from(screen.dimensions().0) {
        let expected = place.filter(|(at, _)| *at == row).map(|(_, column)| column..column + word.len() as u16);
        assert_eq!(anchor.visible_columns(row), expected, "row {row}");
    }
    assert_eq!(anchor.text(), word);
}

fn numbered(rows: std::ops::Range<usize>) -> String {
    rows.map(|n| format!("line {n:04}\r\n")).collect()
}

#[test]
fn a_status_line_that_keeps_changing_leaves_the_selection() {
    let mut screen = VtScreen::new(6, 40);
    screen.feed("answer WANTED here\r\n\r\nworking 0s");
    let anchor = drag_over(&screen, "WANTED");
    for second in 1..30 {
        screen.feed(&format!("\r\x1b[2Kworking {second}s"));
        assert_marks(&anchor, &screen, "WANTED");
    }
}

#[test]
fn new_lines_move_the_selection_up_with_its_text() {
    let mut screen = VtScreen::with_scrollback(6, 40, 100);
    screen.feed(&(numbered(0..50) + "a WANTED b\r\n"));
    let anchor = drag_over(&screen, "WANTED");
    // The history becomes full on the way and its size stops growing.
    for n in 0..95 {
        screen.feed(&numbered(n..n + 1));
        assert_marks(&anchor, &screen, "WANTED");
    }
    screen.scroll_history_lines(92);
    assert!(place_of(&screen, "WANTED").is_some());
    assert_marks(&anchor, &screen, "WANTED");
    screen.scroll_to_live();
    screen.feed(&numbered(0..30));
    assert!(!anchor.follow(&screen, false), "the text left the history");
}

#[test]
fn much_output_at_once_is_counted_with_a_full_history() {
    let mut screen = VtScreen::with_scrollback(6, 40, 3000);
    screen.feed(&(numbered(0..5000) + "a WANTED b\r\n"));
    let anchor = drag_over(&screen, "WANTED");
    screen.feed(&numbered(0..2500));
    assert_eq!(screen.scrollback_available(), 3000);
    assert_marks(&anchor, &screen, "WANTED");
    while place_of(&screen, "WANTED").is_none() {
        assert!(screen.scroll_history_lines(3));
    }
    assert_marks(&anchor, &screen, "WANTED");
}

#[test]
fn a_drag_goes_on_while_output_arrives() {
    let mut screen = VtScreen::new(6, 40);
    screen.feed("\r\n\r\n\r\nfirst START\r\nsecond\r\n");
    let (row, column) = place_of(&screen, "START").unwrap();
    let mut anchor = TextAnchor::at_cell(&screen, row, column, false).unwrap();
    screen.feed("third\r\nfourth\r\n");
    let (end, _) = place_of(&screen, "third").unwrap();
    assert!(anchor.extend(&screen, end, 4));
    assert_eq!(anchor.text(), "START\nsecond\nthird");
    screen.feed("fifth\r\n");
    assert!(anchor.follow(&screen, true));
    assert!(anchor.extend(&screen, end - 1, 2));
    assert_eq!(anchor.text(), "START\nsecond\nthi");
}

#[test]
fn a_program_that_redraws_its_lines_elsewhere_keeps_the_selection() {
    let mut screen = VtScreen::new(8, 40);
    screen.feed("one\r\na WANTED b\r\nprompt");
    let anchor = drag_over(&screen, "WANTED");
    // An interface that erases its lines and prints them one row lower.
    screen.feed("\x1b[2;1H\x1b[J");
    assert!(!anchor.follow(&screen, false));
    assert!(anchor.is_being_redrawn(), "Ctrl+C still copies while it draws");
    screen.feed("new\r\na WANTED b\r\nprompt");
    assert_marks(&anchor, &screen, "WANTED");
    // Lines that scroll above a fixed prompt.
    screen.feed("\x1b[1;6r\x1b[6;1H\r\n\x1b[r");
    assert_marks(&anchor, &screen, "WANTED");
}

#[test]
fn changed_or_removed_text_ends_the_selection() {
    for change in ["\x1b[1;3Hgone!!", "\x1b[1;1H\x1b[2K", "\x1b[1;1H\x1b[J"] {
        let mut screen = VtScreen::new(6, 40);
        screen.feed("a WANTED b\r\nmore");
        let anchor = drag_over(&screen, "WANTED");
        screen.feed(change);
        assert!(!anchor.follow(&screen, false), "{change:?}");
        anchor.missing_since.set(Instant::now().checked_sub(REDRAW * 2));
        assert!(!anchor.is_being_redrawn());
        screen.feed("\x1b[1;1Ha WANTED b");
        assert!(!anchor.follow(&screen, false), "it must not come back later");
    }
}

#[test]
fn a_resize_or_another_screen_ends_the_selection() {
    for change in ["\x1b[?1049h", "\x1b[8;7;50t"] {
        let mut screen = VtScreen::new(6, 40);
        screen.feed("a WANTED b\r\nmore");
        let anchor = drag_over(&screen, "WANTED");
        screen.feed(change);
        assert!(!anchor.follow(&screen, false) && !anchor.is_being_redrawn(), "{change:?}");
    }
}

#[test]
fn short_text_is_not_mistaken_for_another_place() {
    let mut screen = VtScreen::new(6, 40);
    screen.feed("ok\r\n\r\nok\r\n");
    let mut anchor = TextAnchor::at_cell(&screen, 0, 0, false).unwrap();
    assert!(anchor.extend(&screen, 0, 1));
    screen.feed("\x1b[1;1H\x1b[2K");
    assert!(!anchor.follow(&screen, false));
}
