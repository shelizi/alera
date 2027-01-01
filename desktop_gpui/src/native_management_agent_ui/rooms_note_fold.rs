//! Where the explanation on a card is cut. A short one shows in full, and a
//! long one by how high it would be drawn beside the height of its chat.

/// The size of small words, and the height of one of their lines.
const FONT: f32 = 12.;
const LINE: f32 = 19.5;
/// The most of the chat that one explanation takes.
const SHARE: f32 = 0.4;
const FEWEST_LINES: usize = 8;

/// The lines a folded explanation shows. In steps, so it does not change with
/// every line by which the chat grows or shrinks.
fn lines_for(height: f32) -> usize {
    let lines = (height * SHARE / LINE) as usize;
    (lines / 4 * 4).max(FEWEST_LINES)
}

/// A guess at the width of one letter. Those of East Asia are square.
fn advance(letter: char) -> f32 {
    if letter >= '\u{2e80}' {
        FONT
    } else {
        FONT * 0.55
    }
}

/// Where `text` is cut, or None when all of it is shown, which it also is when
/// cutting would hide only a little.
pub(super) fn fold_note(text: &str, width: f32, height: f32) -> Option<usize> {
    let lines = lines_for(height);
    let (mut line, mut used, mut cut) = (1, 0., None);
    for (at, letter) in text.trim_end().char_indices() {
        let wide = advance(letter);
        if letter == '\n' || used + wide > width {
            line += 1;
            used = 0.;
            if line == lines + 1 {
                cut = Some(at);
            }
        }
        if letter != '\n' {
            used += wide;
        }
    }
    cut.filter(|_| line > lines + lines / 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explanation_of_some_lines_shows_in_full() {
        assert_eq!(fold_note(&"one line\n".repeat(7), 500., 800.), None);
        assert_eq!(fold_note(&"字".repeat(400), 500., 800.), None);
    }

    #[test]
    fn only_a_very_long_one_is_cut() {
        // 800 high gives 16 lines, and 4 more are not worth hiding.
        assert_eq!(fold_note(&"line\n".repeat(20), 500., 800.), None);
        let long = "line\n".repeat(21);
        let at = fold_note(&long, 500., 800.).unwrap();
        assert_eq!(long[..at].lines().count(), 16);
    }

    #[test]
    fn a_small_chat_still_shows_the_beginning() {
        let long = "line\n".repeat(40);
        let at = fold_note(&long, 300., 200.).unwrap();
        assert_eq!(long[..at].lines().count(), FEWEST_LINES);
    }
}
