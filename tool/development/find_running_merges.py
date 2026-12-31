"""Prints the Git ref locks in repositories the lead's merge batches use.

Usage: python tool/development/find_running_merges.py RUNTIME_SQLITE

The Host holds a lock on both branches from the check of a batch merge until the
branch has moved. It exits with 3 when a lock exists, 0 when none does. A lock
left behind by a crash is reported too.

Read-only, and works with every Host that runs batch merges.
"""
from contextlib import closing
from pathlib import Path
import sqlite3
import sys

FOUND = 3


def integration_worktrees(database):
    uri = Path(database).resolve().as_uri() + "?mode=ro"
    with closing(sqlite3.connect(uri, uri=True, timeout=10)) as connection:
        tables = {row[0] for row in connection.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        # A Host without merge batches never created the table.
        if "mergeBatchBranches" not in tables:
            return []
        return [row[0] for row in connection.execute(
            "SELECT DISTINCT w.path FROM mergeBatchBranches b JOIN workspaces w ON w.id = b.workspaceId"
        )]


def common_git_directory(worktree):
    """The folder that holds the branches, or None when the worktree is gone."""
    git = Path(worktree) / ".git"
    if git.is_file():
        target = git.read_text(encoding="utf-8").removeprefix("gitdir:").strip()
        git = Path(worktree) / target
    if not git.is_dir():
        return None
    common = git / "commondir"
    if common.is_file():
        git = git / common.read_text(encoding="utf-8").strip()
    return git.resolve()


def branch_locks(database):
    repositories = {common_git_directory(path) for path in integration_worktrees(database)}
    repositories.discard(None)
    return sorted(str(lock) for git in repositories for lock in (git / "refs" / "heads").rglob("*.lock"))


def main():
    sys.stdout.reconfigure(errors="replace")
    locks = branch_locks(sys.argv[1])
    for lock in locks:
        print(lock)
    return FOUND if locks else 0


if __name__ == "__main__":
    sys.exit(main())
