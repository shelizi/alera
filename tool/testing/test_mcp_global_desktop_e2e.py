"""Headless checks of the disposable live desktop acceptance fixture."""
import os
from pathlib import Path
import tempfile
import unittest

import mcp_global_desktop_e2e as fixture


class FixtureTests(unittest.TestCase):
    def test_root_must_be_a_dedicated_build_child(self):
        root = fixture.BUILD / "mcp-global-e2e-fixture"
        self.assertEqual(fixture.checked_root(root), root.resolve())
        for path in (fixture.ROOT, fixture.BUILD, root / "nested", fixture.BUILD / "ordinary"):
            with self.assertRaises(AssertionError):
                fixture.checked_root(path)

    def test_pdf_page_tree_stream_lengths_and_xref_offsets(self):
        with tempfile.TemporaryDirectory(prefix="alera-pdf-fixture-") as directory:
            path = Path(directory) / "preview.pdf"
            fixture.pdf_fixture(path, fixture.PDF_MARK)
            data = path.read_bytes()
            self.assertIn(b"/Count 18", data)
            self.assertEqual(data.count(b"/Type /Page "), 18)
            self.assertEqual(data.count(fixture.PDF_MARK.encode()), 1)
            xref = int(data.split(b"startxref\n")[1].splitlines()[0])
            self.assertEqual(data[xref:xref + 4], b"xref")
            rows = data[xref:].splitlines()
            size = int(rows[1].split()[1])
            self.assertEqual(size, 40)
            for index, row in enumerate(rows[3:3 + size - 1], 1):
                offset = int(row.split()[0])
                self.assertTrue(data[offset:].startswith(f"{index} 0 obj\n".encode()))
            for block in data.split(b"stream\n")[1::2]:
                self.assertTrue(block.startswith(b"BT "))

    def test_actual_git_fixture_stays_clean_and_pins_the_expected_late_content(self):
        with tempfile.TemporaryDirectory(prefix="alera-git-fixture-") as directory:
            root = Path(directory)
            (root / "empty-hooks").mkdir()
            env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                       HOME=str(root), USERPROFILE=str(root))
            for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
                env.pop(name, None)
            path = root / "repo"
            base, topic = fixture.setup_repo(path, fixture.MARK_B, env, large=True)
            self.assertNotEqual(base, topic)
            self.assertEqual(fixture.git(path, "rev-parse", "HEAD", env=env), base)
            self.assertEqual(fixture.git(path, "status", "--porcelain", env=env), "")
            self.assertEqual(fixture.git(path, "rev-list", "--count", "topic", env=env), "35")
            names = fixture.git(path, "diff", "--name-only", base, topic, env=env).splitlines()
            self.assertEqual(len(names), 27)
            self.assertEqual(names[22], "file22.txt")
            self.assertIn(fixture.CLASSIC_DIFF_MARK,
                          fixture.git(path, "show", f"{topic}:file22.txt", env=env))


if __name__ == "__main__":
    unittest.main()
