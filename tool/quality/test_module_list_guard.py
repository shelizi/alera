import unittest

from module_list_guard import problems, union_files


class ModuleListGuardTest(unittest.TestCase):
    def test_accepts_a_sorted_list(self):
        source = "// List.\nmod actor;\npub(crate) mod b;\nmod b_c;\n\nuse actor::*;\n"
        self.assertEqual(problems(source), [])

    def test_rejects_what_a_union_merge_can_leave_behind(self):
        self.assertIn("twice", problems("mod a;\nmod a;\n")[0])
        self.assertIn("before", problems("mod b;\nmod a;\n")[0])
        self.assertIn("only", problems("#[cfg(test)]\nmod a;\n")[0])
        self.assertIn("only", problems("use actor::*;\nuse actor::*;\n")[0])

    def test_reads_the_union_files_from_the_attributes(self):
        attributes = "* text=auto\n# a merge=union\nsrc/mod.rs merge=union\n"
        self.assertEqual(union_files(attributes), ["src/mod.rs"])


if __name__ == "__main__":
    unittest.main()
