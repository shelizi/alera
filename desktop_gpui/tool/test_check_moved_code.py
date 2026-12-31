import unittest

from check_moved_code import compare

MAIN = "desktop_gpui/src/main.rs"
PART = "desktop_gpui/src/native_part.rs"

BEFORE = """\
mod other;
use std::path::Path;

/// What is shown.
#[derive(Clone)]
struct Shown {
    /// The row.
    row: usize,
}

struct Workbench;

impl Workbench {
    /// Tells the row.
    fn first(&mut self, text: &str) -> usize {
        // Counted by hand, because `}` may appear in "text }".
        let quote = '"';
        text.len()
    }

    #[cfg(windows)]
    async fn second<'a>(&'a self) {
        call(r#"a " { b"#, "one
  two");
    }
}

fn main() {}
"""

FIRST = """\
    /// Tells the row.
    fn first(&mut self, text: &str) -> usize {
        // Counted by hand, because `}` may appear in "text }".
        let quote = '"';
        text.len()
    }
"""


def moved(part=FIRST, rest=None, header="//! A part.\nuse super::*;\n\nimpl Workbench {\n"):
    assert FIRST + "\n" in BEFORE
    main = BEFORE.replace(FIRST + "\n", "") if rest is None else rest
    return {MAIN: main.replace("mod other;", "mod native_part;\nmod other;"), PART: header + part + "}\n"}


class MovedCodeTest(unittest.TestCase):
    def check(self, after, before=None):
        return compare(before or {MAIN: BEFORE}, after)

    def assert_fails(self, after, text, before=None):
        failures = "\n".join(self.check(after, before).failures)
        self.assertIn(text, failures)

    def test_a_pure_move_passes_and_lists_the_declarations(self):
        result = self.check(moved(FIRST.replace("fn first", "pub(super) fn first")))
        self.assertEqual(result.failures, [])
        self.assertEqual([old.name for old, _ in result.moved], ["fn first"])
        self.assertEqual(result.visibility, 1)
        self.assertIn(f"{MAIN}: + mod native_part;", result.reviews)
        self.assertIn(f"{PART}: + use super::*;", result.reviews)

    def test_a_wrapped_signature_passes(self):
        wrapped = FIRST.replace(
            "fn first(&mut self, text: &str)",
            "pub(super) fn first(\n        &mut self,\n        text: &str,\n    )",
        )
        self.assertEqual(self.check(moved(wrapped)).failures, [])

    def test_windows_line_ends_and_another_depth_pass(self):
        after = {file: text.replace("\n", "\r\n") for file, text in moved().items()}
        self.assertEqual(self.check(after).failures, [])
        deeper = "".join(f"    {line}\n" for line in FIRST.splitlines())
        self.assertEqual(self.check(moved(deeper)).failures, [])

    def test_changed_code_comments_and_attributes_fail(self):
        self.assert_fails(moved(FIRST.replace("text.len()", "text.len() + 1")), "fn first changed")
        self.assert_fails(moved(FIRST.replace("Counted by hand", "Counted")), "fn first changed")
        self.assert_fails(moved("    #[inline]\n" + FIRST), "fn first changed")
        self.assert_fails(moved(header="use super::*;\n\n#[cfg(windows)]\nimpl Workbench {\n"), "first")

    def test_two_swapped_lines_fail(self):
        lines = FIRST.splitlines(keepends=True)
        lines[3], lines[4] = lines[4], lines[3]
        self.assert_fails(moved("".join(lines)), "fn first changed")

    def test_the_inside_of_a_string_is_never_layout(self):
        self.assert_fails({MAIN: BEFORE.replace("  two", "    two")}, "fn second changed")

    def test_a_lost_and_a_doubled_item_fail(self):
        self.assert_fails(moved(part=""), "fn first is gone")
        self.assert_fails(moved(rest=BEFORE), "fn first is new")

    def test_the_visibility_of_a_field_may_change_but_not_its_type(self):
        self.assertEqual(self.check({MAIN: BEFORE.replace("row: usize", "pub(super) row: usize")}).failures, [])
        self.assert_fails({MAIN: BEFORE.replace("row: usize", "row: u32")}, "struct Shown changed")

    def test_a_trait_implementation_moves_as_a_whole(self):
        code = "impl Render for Workbench {\n    fn render(&self) {\n        one();\n    }\n}\n"
        before = {MAIN: BEFORE + code}
        self.assertEqual(self.check({MAIN: BEFORE, PART: "use super::*;\n" + code}, before).failures, [])
        self.assert_fails({MAIN: BEFORE, PART: code.replace("one", "two")}, "changed", before)

    def test_paths_that_depend_on_the_place_are_reported(self):
        code = 'fn picture() { show(include_bytes!("a.png"), super::size()); }\n'
        before = {MAIN: BEFORE + code}
        result = self.check({MAIN: BEFORE, PART: code}, before)
        self.assertEqual(result.failures, [])
        self.assertTrue(any("include_bytes!, super::" in line for line in result.reviews))
        self.assert_fails({MAIN: BEFORE, "desktop_gpui/src/part/a.rs": code}, "changed its folder", before)

    def test_unreadable_code_fails(self):
        self.assert_fails({MAIN: "fn main() {"}, "cannot be read")


if __name__ == "__main__":
    unittest.main()
