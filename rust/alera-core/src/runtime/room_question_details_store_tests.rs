use super::*;

#[test]
fn details_come_before_the_question_and_can_be_left_out_again() {
    let details = Some(" It is slow.\nThe disk is full. ");
    let text = with_details(details, "Clean up?\n\n- Yes".into());
    assert_eq!(text, "It is slow.\nThe disk is full.\n\nClean up?\n\n- Yes");
    assert_eq!(
        without_question_details(&text, details),
        "Clean up?\n\n- Yes"
    );
    assert_eq!(without_question_details("Clean up?", None), "Clean up?");
}

#[test]
fn details_have_a_limit() {
    assert!(check_details(None).is_ok());
    assert!(check_details(Some("line\nline")).is_ok());
    assert!(check_details(Some(&"x".repeat(MAX_QUESTION_DETAILS_CHARS + 1))).is_err());
    for wrong in ["", " \n", "a\u{7}"] {
        assert!(check_details(Some(wrong)).is_err());
    }
}
