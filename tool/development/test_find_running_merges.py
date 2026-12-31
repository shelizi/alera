"""Test of find_running_merges.py on a made-up database and repository.

Usage: python tool/development/test_find_running_merges.py
"""
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("find_running_merges.py")


class FindRunningMerges(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        # A linked worktree keeps its branches in the common folder.
        self.common = self.root / "repo" / ".git"
        linked = self.common / "worktrees" / "integration"
        (self.common / "refs" / "heads" / "feat").mkdir(parents=True)
        linked.mkdir(parents=True)
        (linked / "commondir").write_text("../..\n", encoding="utf-8")
        worktree = self.root / "整合 worktree"
        worktree.mkdir()
        (worktree / ".git").write_text(f"gitdir: {linked}\n", encoding="utf-8")
        self.database = self.root / "runtime.sqlite"
        with closing(sqlite3.connect(self.database)) as connection, connection:
            connection.execute("CREATE TABLE workspaces (id TEXT, path TEXT)")
            connection.execute("CREATE TABLE mergeBatchBranches (workspaceId TEXT)")
            connection.execute("INSERT INTO workspaces VALUES ('w', ?), ('gone', ?)",
                               (str(worktree), str(self.root / "gone")))
            connection.execute("INSERT INTO mergeBatchBranches VALUES ('w'), ('gone')")

    def run_script(self):
        return subprocess.run([sys.executable, str(SCRIPT), str(self.database)],
                              capture_output=True, text=True, timeout=30)

    def test_no_lock(self):
        result = self.run_script()
        self.assertEqual((result.returncode, result.stdout), (0, ""), result.stderr)

    def test_lock_of_a_batch_repository(self):
        (self.common / "refs" / "heads" / "feat" / "one.lock").touch()
        result = self.run_script()
        self.assertEqual(result.returncode, 3, result.stderr)
        self.assertIn("one.lock", result.stdout)

    def test_database_without_merge_batches(self):
        with closing(sqlite3.connect(self.database)) as connection, connection:
            connection.execute("DROP TABLE mergeBatchBranches")
        self.assertEqual(self.run_script().returncode, 0)

    def test_unreadable_database_is_not_reported_as_idle(self):
        self.database.write_bytes(b"not a database" * 100)
        self.assertNotIn(self.run_script().returncode, (0, 3))


if __name__ == "__main__":
    unittest.main()
