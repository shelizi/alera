"""Tests restore_room_messages.py with small databases of its own.

Usage: python tool/development/test_restore_room_messages.py
"""
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

import restore_room_messages as tool

SCHEMA = """
CREATE TABLE projects(id TEXT PRIMARY KEY);
CREATE TABLE rooms(projectId TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE, readSequence INTEGER NOT NULL DEFAULT 0);
CREATE TABLE roomState(id INTEGER PRIMARY KEY, readSequence INTEGER NOT NULL DEFAULT 0);
CREATE TABLE roomMessages(sequence INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
    projectId TEXT REFERENCES projects(id) ON DELETE CASCADE, author TEXT NOT NULL, text TEXT NOT NULL,
    replyTo TEXT, event TEXT, assignmentId TEXT, turnSequence INTEGER, delivery TEXT, problem TEXT,
    UNIQUE(assignmentId,event,turnSequence));
CREATE TABLE roomQuestions(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
    questions TEXT NOT NULL, answers TEXT, closedAt TEXT, ended TEXT, toldAt TEXT);
CREATE TABLE roomAttachments(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE, items TEXT NOT NULL);
CREATE TABLE roomPins(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE, pinnedAt TEXT NOT NULL);
CREATE TABLE roomHolds(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE, until TEXT NOT NULL);
CREATE TABLE roomRecalls(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE, delivery TEXT NOT NULL, askedAt TEXT NOT NULL);
CREATE TABLE roomNotices(sequence INTEGER PRIMARY KEY AUTOINCREMENT, messageId TEXT NOT NULL UNIQUE REFERENCES roomMessages(id) ON DELETE CASCADE, kind TEXT NOT NULL);
CREATE TABLE roomChanges(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE, changes TEXT NOT NULL);
CREATE TABLE roomChangeDiffs(messageId TEXT NOT NULL REFERENCES roomChanges(messageId) ON DELETE CASCADE, path TEXT NOT NULL, diff TEXT NOT NULL, PRIMARY KEY(messageId,path));
CREATE TABLE roomMessageCopies(messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE, originalId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE);
CREATE TRIGGER roomMessageCopyGone AFTER DELETE ON roomMessageCopies BEGIN DELETE FROM roomMessages WHERE id=OLD.messageId; END;
CREATE TABLE roomAlsoAnswered(messageId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE,
    answeredId TEXT NOT NULL REFERENCES roomMessages(id) ON DELETE CASCADE, PRIMARY KEY(messageId,answeredId)) WITHOUT ROWID;
"""
PARTS = ["roomQuestions", "roomAttachments", "roomPins", "roomHolds", "roomRecalls", "roomNotices", "roomChanges",
         "roomChangeDiffs", "roomMessageCopies", "roomAlsoAnswered"]


class Restoring(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        (self.folder / "host").mkdir()
        self.live, self.backup = self.folder / "host" / "runtime.sqlite", self.folder / "backup.sqlite"
        self.kept = 20
        # The numbers of the tool would make every test slow.
        with closing(self.open(self.backup)) as old:
            old.executescript(SCHEMA)
            old.executescript("INSERT INTO projects VALUES('p'),('gone'); INSERT INTO roomState VALUES(1,60); INSERT INTO rooms VALUES('p',0);")
            for n in range(1, 41):
                old.execute("INSERT INTO roomMessages(id,projectId,author,text) VALUES(?,'p','bot',?)", (f"m{n}", f"secret {n}"))

    def open(self, path):
        connection = sqlite3.connect(path, isolation_level=None)
        connection.execute("PRAGMA foreign_keys=ON")
        return connection

    def change(self, path, *statements):
        with closing(self.open(path)) as connection:
            for statement in statements:
                connection.execute(statement)

    def ask(self, path, query):
        with closing(self.open(path)) as connection:
            return connection.execute(query).fetchall()

    def go_on(self, *statements):
        """The live database goes on from the backup and clears away 1 to 20 and what is named."""
        with closing(self.open(self.backup)) as old, closing(self.open(self.live)) as live:
            old.backup(live)
        self.change(self.live, "PRAGMA journal_mode=WAL", "DELETE FROM roomMessages WHERE sequence<=20", *statements)

    def run_tool(self, *extra, source="--from", path=None, fails=False):
        code = f"import sys; sys.path.insert(0, {str(Path(__file__).parent)!r}); import restore_room_messages as t; t.KEPT={self.kept}; t.main()"
        done = subprocess.run(
            [sys.executable, "-c", code, "--database", str(self.live), source, str(path or self.backup), *extra],
            capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode != 0, fails, done.stdout + done.stderr)
        self.assertNotIn("secret", done.stdout + done.stderr)
        return done.stdout + done.stderr

    def everything(self, path):
        return {table: self.ask(path, f"SELECT * FROM {table} ORDER BY 1,2")
                for table in ["roomMessages", *PARTS, "rooms", "roomState", "sqlite_sequence"]}

    def test_counting_writes_nothing_and_leaves_no_file(self):
        self.go_on()
        before = self.everything(self.live)
        data = self.backup.read_bytes()
        self.assertIn("roomMessages: 20", self.run_tool())
        self.assertEqual(self.everything(self.live), before)
        self.assertEqual([file.name for file in self.live.parent.iterdir()], ["runtime.sqlite"])
        self.assertEqual(self.backup.read_bytes(), data)

    def test_what_is_missing_comes_back_once_and_the_rest_stays(self):
        self.change(self.backup, "INSERT INTO roomAttachments VALUES('m3','[]')", "INSERT INTO roomAttachments VALUES('m30','[]')",
                    "INSERT INTO roomAlsoAnswered VALUES('m30','m5')")
        self.go_on("UPDATE roomMessages SET text='changed' WHERE id='m30'", "UPDATE roomAttachments SET items='[1]'",
                   "INSERT INTO roomMessages(id,projectId,author,text) VALUES('new','p','user','x')")
        before = self.everything(self.live)
        self.run_tool("--write")
        after = self.everything(self.live)
        self.assertEqual([row[:2] for row in after["roomMessages"]], [(n, f"m{n}") for n in range(1, 41)] + [(41, "new")])
        for table, rows in before.items():
            self.assertLessEqual(set(rows), set(after[table]), table)
        self.assertEqual(after["roomAttachments"], [("m3", "[]"), ("m30", "[1]")])
        self.assertEqual(after["roomAlsoAnswered"], [("m30", "m5")])
        self.assertEqual(after["sqlite_sequence"], before["sqlite_sequence"])
        self.assertIn("roomMessages: 0", self.run_tool("--write"))
        self.assertEqual(self.everything(self.live), after)

    def test_nothing_old_starts_again(self):
        self.change(
            self.backup, *[f"UPDATE roomMessages SET delivery='{state}' WHERE id='m{n}'" for n, state in enumerate(
                ["queued", "sending", "answering", "delivered", "answered", "cancelled"], 1)],
            "INSERT INTO roomHolds VALUES('m1','9')", "INSERT INTO roomRecalls VALUES('m3','queued','1')",
            "INSERT INTO roomPins VALUES('m7','1')", "INSERT INTO roomNotices(messageId,kind) VALUES('m8','asks')",
            "INSERT INTO roomQuestions VALUES('m9','[]',NULL,NULL,NULL,NULL)",
            "INSERT INTO roomQuestions VALUES('m10','[]',NULL,'1','{}',NULL)",
            "INSERT INTO roomQuestions VALUES('m11','[]','[1]','1',NULL,'2')")
        self.go_on()
        self.assertIn("marked as over: 6", self.run_tool("--write"))
        states = [state for (state,) in self.ask(self.live, "SELECT delivery FROM roomMessages WHERE sequence<=6 ORDER BY sequence")]
        self.assertEqual(states, ["uncertain", "uncertain", "interrupted", "interrupted", "answered", "cancelled"])
        for table in ["roomHolds", "roomPins", "roomNotices"]:
            self.assertEqual(self.ask(self.live, f"SELECT * FROM {table}"), [])
        self.assertEqual(self.ask(self.live, "SELECT delivery FROM roomRecalls"), [("uncertain",)])
        self.assertEqual(self.ask(self.live, "SELECT COUNT(*) FROM roomQuestions WHERE closedAt IS NULL OR toldAt IS NULL"), [(0,)])
        self.assertEqual(self.ask(self.live, "SELECT * FROM roomQuestions WHERE messageId='m11'"), [("m11", "[]", "[1]", "1", None, "2")])

    def test_only_what_was_cleared_away_comes_back(self):
        self.change(
            self.backup, "UPDATE roomMessages SET projectId='gone' WHERE id='m2'",
            "UPDATE roomMessages SET author='worker',assignmentId='a',text='secret end' WHERE id='m3'",
            "UPDATE roomMessages SET assignmentId='b',event='reported',turnSequence=1 WHERE id='m4'")
        self.go_on(
            "DELETE FROM projects WHERE id='gone'", "DELETE FROM roomMessages WHERE id='m39'",
            "INSERT INTO roomMessages(id,projectId,author,text,assignmentId,event,turnSequence) VALUES('r','p','worker','secret end.','a','reported',1),('s','p','worker','y','b','reported',1)",
            "UPDATE roomState SET readSequence=10", "UPDATE roomMessages SET sequence=6 WHERE id='m40'")
        text = self.run_tool("--write")
        for why, count in [("their project is gone", 1), ("newer than what was cleared away", 1), ("a step that became the report", 1),
                           ("their place is taken", 2), ("they would be unread", 10)]:
            self.assertIn(f"Left out, {why}: {count}\n", text)
        self.assertEqual(self.ask(self.live, "SELECT id FROM roomMessages WHERE sequence<=20 ORDER BY sequence"),
                         [("m1",), ("m5",), ("m40",), ("m7",), ("m8",), ("m9",), ("m10",)])

    def test_a_small_project_lost_nothing(self):
        self.go_on("DELETE FROM roomMessages WHERE sequence>30")
        self.assertIn("Left out, newer than what was cleared away: 30", self.run_tool("--write"))

    def test_a_copy_goes_with_its_message(self):
        self.change(self.backup, "INSERT INTO roomMessageCopies VALUES('m21','m20'),('m6','m35')")
        self.go_on("DELETE FROM roomMessages WHERE id='m35'",
                   "INSERT INTO roomMessages(id,projectId,author,text) VALUES('x','p','user','x'),('y','p','user','x')")
        self.assertIn("Left out, a copy without its message: 1", self.run_tool("--write"))
        self.assertEqual(self.ask(self.live, "SELECT * FROM roomMessageCopies"), [("m21", "m20")])
        self.assertEqual(self.ask(self.live, "SELECT COUNT(*) FROM roomMessages WHERE id IN ('m20','m21')"), [(2,)])

    def test_old_reports_do_not_push_out_newer_differences(self):
        self.change(self.backup, *[statement for n in [4, 5, 30] for statement in (
            f"INSERT INTO roomChanges VALUES('m{n}','{{}}')", f"INSERT INTO roomChangeDiffs VALUES('m{n}','a','d')")])
        self.go_on()
        self.run_tool("--write")
        self.assertEqual(self.ask(self.live, "SELECT messageId FROM roomChanges ORDER BY rowid"), [("m4",), ("m5",), ("m30",)])
        self.assertEqual(len(self.ask(self.live, "SELECT * FROM roomChangeDiffs")), 3)

    def test_databases_of_different_versions_fit(self):
        self.change(self.backup, "INSERT INTO roomQuestions VALUES('m9','[]','[1]','1',NULL,NULL)", "DROP TABLE roomRecalls",
                    "ALTER TABLE roomMessages ADD COLUMN dropped TEXT")
        self.go_on("ALTER TABLE roomMessages DROP COLUMN dropped", "ALTER TABLE roomQuestions ADD COLUMN details TEXT",
                   "CREATE TABLE roomRecalls(messageId TEXT PRIMARY KEY)")
        self.assertIn("roomMessages: 20", self.run_tool("--write"))
        self.assertEqual(self.ask(self.live, "SELECT messageId,details FROM roomQuestions"), [("m9", None)])

    def test_a_running_host_keeps_its_database(self):
        self.go_on()
        before = self.everything(self.live)
        with tool.host_stopped(self.live):
            self.assertIn("Stop it first", self.run_tool("--write", fails=True))
            self.assertIn("Stop it first", self.run_tool(source="--undo", fails=True))
            self.assertIn("roomMessages: 20", self.run_tool())
        self.assertEqual(self.everything(self.live), before)
        self.assertIn("roomMessages: 20", self.run_tool("--write"))

    def test_a_failure_writes_nothing(self):
        self.go_on("CREATE TRIGGER no BEFORE INSERT ON roomMessages WHEN NEW.id='m15' BEGIN SELECT RAISE(ABORT,'no'); END")
        before = self.everything(self.live)
        self.run_tool("--write", fails=True)
        self.assertEqual(self.everything(self.live), before)

    def test_a_backup_that_was_not_closed_is_read_whole(self):
        self.go_on()
        with closing(self.open(self.backup)) as old:
            old.execute("PRAGMA journal_mode=WAL")
            old.execute("PRAGMA wal_autocheckpoint=0")
            old.execute("UPDATE roomMessages SET text='late' WHERE id='m1'")
            self.run_tool("--write")
        self.assertEqual(self.ask(self.live, "SELECT text FROM roomMessages WHERE id='m1'"), [("late",)])

    def test_undo_puts_the_saved_database_back(self):
        self.go_on()
        before = self.everything(self.live)
        self.run_tool("--write")
        (saved,) = self.live.parent.glob("*.before-room-restore-*.sqlite")
        self.run_tool(source="--undo", path=saved)
        self.assertEqual(self.everything(self.live), before)
        self.assertEqual(len(list(self.live.parent.glob("*.before-room-restore-*.sqlite"))), 2)


if __name__ == "__main__":
    unittest.main()
