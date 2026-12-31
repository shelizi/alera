"""Puts messages of the group chat back that older versions removed.

Usage:
  python tool/development/restore_room_messages.py --database RUNTIME_SQLITE --from BACKUP_SQLITE
  python tool/development/restore_room_messages.py --database RUNTIME_SQLITE --from BACKUP_SQLITE --write
  python tool/development/restore_room_messages.py --database RUNTIME_SQLITE --undo SAVED_SQLITE

Up to version 1.32 the Host kept 2000 messages of each project. The first form
only counts what would come back, also while the Host runs. The second one
needs the Host to be stopped, saves the database beside itself and then adds
everything in one transaction. The third one puts such a saved database back.
Nothing that is there is changed, and no text of a message is printed. See
docs/room-message-restore.md.
"""
import argparse
from contextlib import closing, contextmanager
from datetime import datetime, timezone
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

# What the older versions kept of each project.
KEPT = 2000
# Of so many reports the Host keeps the differences of each file.
KEPT_DIFFS = 100
# Rows that belong to one message. Left out on purpose: pins (a pinned message
# was never removed, so the user unpinned it since), notices (they would reach
# phones again), holds and places in a queue (nothing is sent again).
PARTS = [
    "roomQuestions", "roomCloseQuestions", "roomPeerStopQuestions",
    "roomAttachments", "roomReportPictures", "roomHandoffs", "roomRecalls",
    "roomTerminals", "shownWorktrees", "assignmentEventTitles",
]
LINKS = [("roomMessageCopies", "originalId"), ("roomAlsoAnswered", "answeredId")]


class Refused(Exception):
    pass


def tables(connection, schema):
    return {name for (name,) in connection.execute(f"SELECT name FROM {schema}.sqlite_master WHERE type='table'")}


def shared_columns(connection, table):
    """The backup may be older or newer than the database."""
    def of(schema):
        return [row[1] for row in connection.execute(f"PRAGMA {schema}.table_info({table})")]

    there = of("main")
    return [name for name in of("old") if name in there]


def choose(connection):
    """The IDs that come back, oldest first, and why others do not."""
    old = connection.execute(
        "SELECT id,sequence,projectId,author,event,assignmentId,turnSequence,text FROM old.roomMessages ORDER BY sequence").fetchall()
    ids = {id for (id,) in connection.execute("SELECT id FROM main.roomMessages")}
    sequences = {n for (n,) in connection.execute("SELECT sequence FROM main.roomMessages")}
    events = set(connection.execute(
        "SELECT assignmentId,event,turnSequence FROM main.roomMessages WHERE assignmentId IS NOT NULL AND event IS NOT NULL AND turnSequence IS NOT NULL"))
    projects = {id for (id,) in connection.execute("SELECT id FROM main.projects")}
    read = connection.execute("SELECT COALESCE(MAX(readSequence),0) FROM main.roomState").fetchone()[0]
    read_of = dict(connection.execute("SELECT projectId,readSequence FROM main.rooms"))
    reports = {}
    for work, text in connection.execute("SELECT assignmentId,text FROM main.roomMessages WHERE event='reported'"):
        reports.setdefault(work, []).append(text)
    originals = {}
    if "roomMessageCopies" in tables(connection, "old"):
        originals = dict(connection.execute("SELECT messageId,originalId FROM old.roomMessageCopies"))

    # Only the oldest ones of a project were cleared away. A newer one that is
    # missing was removed for another reason and stays away.
    limits = {}

    def limit(project):
        if project not in limits:
            row = connection.execute(
                "SELECT sequence FROM main.roomMessages WHERE projectId IS ? ORDER BY sequence DESC LIMIT 1 OFFSET ?",
                (project, KEPT - 1)).fetchone()
            limits[project] = row[0] if row else 0
        return limits[project]

    sequence_of = {row[0]: row[1] for row in old}
    chosen, skipped = [], {}

    def reason(id, sequence, project, author, event, work, turn, text):
        if project is not None and project not in projects:
            return "their project is gone"
        original = originals.get(id)
        if min(sequence, sequence_of.get(original, sequence)) > limit(project):
            return "newer than what was cleared away"
        if author == "worker" and event is None and work and text.strip() and any(
                report.strip().startswith(text.strip()) for report in reports.get(work, [])):
            return "a step that became the report"
        if sequence in sequences or (None not in (work, event, turn) and (work, event, turn) in events):
            return "their place is taken"
        if author != "user" and sequence > max(read, read_of.get(project, 0)):
            return "they would be unread"
        return None

    for row in old:
        if row[0] in ids:
            continue
        why = reason(*row)
        if why:
            skipped[why] = skipped.get(why, 0) + 1
        else:
            chosen.append(row[0])
    # A copy goes with its message.
    known = ids | set(chosen)
    alone = {id for id in chosen if id in originals and originals[id] not in known}
    if alone:
        skipped["a copy without its message"] = len(alone)
    return [id for id in chosen if id not in alone], skipped


def add(connection, table, where, order="rowid", how="INSERT"):
    names = ",".join(shared_columns(connection, table))
    return connection.execute(
        f"{how} INTO main.{table}({names}) SELECT {names} FROM old.{table} WHERE {where} ORDER BY {order}").rowcount


def restore(connection, now):
    """Adds what is missing within the open transaction, and counts it."""
    here, there = tables(connection, "main"), tables(connection, "old")
    if "roomMessages" not in here or "roomMessages" not in there:
        raise Refused("One of the databases has no group chat.")
    broken = len(connection.execute("PRAGMA main.foreign_key_check").fetchall())
    before = connection.execute("SELECT COUNT(*) FROM main.roomMessages").fetchone()[0]
    chosen, skipped = choose(connection)
    connection.execute("CREATE TEMP TABLE back(id TEXT PRIMARY KEY)")
    connection.executemany("INSERT INTO temp.back VALUES(?)", [(id,) for id in chosen])
    mine = "messageId IN (SELECT id FROM temp.back)"
    counts = {"roomMessages": add(connection, "roomMessages", "id IN (SELECT id FROM temp.back)", "sequence")}
    # Whatever was on its way then is over. Nothing may send or answer it now.
    settled = connection.execute(
        "UPDATE main.roomMessages SET delivery=CASE WHEN delivery IN ('queued','sending') THEN 'uncertain' ELSE 'interrupted' END"
        " WHERE id IN (SELECT id FROM temp.back) AND delivery IN ('queued','sending','answering','delivered')").rowcount
    both = here & there
    for table in PARTS:
        if table in both:
            # A row that is there in another message stays as it is.
            counts[table] = add(connection, table, mine, how="INSERT OR IGNORE")
    if "roomQuestions" in both:
        names = shared_columns(connection, "roomQuestions")
        settled += connection.execute(
            f"UPDATE main.roomQuestions SET closedAt=? WHERE {mine} AND closedAt IS NULL", (now,)).rowcount
        # No Bot is told now how an old question ended.
        if "toldAt" in names:
            connection.execute(f"UPDATE main.roomQuestions SET toldAt=? WHERE {mine} AND toldAt IS NULL", (now,))
    if "roomRecalls" in both:
        settled += connection.execute(
            f"UPDATE main.roomRecalls SET delivery='uncertain' WHERE {mine} AND delivery IN ('queued','sending')").rowcount
    for table, other in LINKS:
        if table in both:
            known = "(SELECT id FROM main.roomMessages)"
            counts[table] = add(
                connection, table,
                f"(({mine}) OR {other} IN (SELECT id FROM temp.back)) AND messageId IN {known} AND {other} IN {known}"
                f" AND NOT EXISTS(SELECT 1 FROM main.{table} n WHERE n.messageId=old.{table}.messageId AND n.{other}=old.{table}.{other})",
                "messageId")
    if "roomChanges" in both:
        # The Host drops the differences of all but the last reports in the
        # order of these rows, so the old ones go before all others.
        rows = connection.execute(f"SELECT messageId,changes FROM old.roomChanges WHERE {mine} ORDER BY rowid DESC").fetchall()
        first = connection.execute("SELECT COALESCE(MIN(rowid),1) FROM main.roomChanges").fetchone()[0]
        connection.executemany(
            "INSERT INTO main.roomChanges(rowid,messageId,changes) VALUES(?,?,?)",
            [(first - 1 - at, *row) for at, row in enumerate(rows)])
        counts["roomChanges"] = len(rows)
        if "roomChangeDiffs" in both:
            counts["roomChangeDiffs"] = add(
                connection, "roomChangeDiffs",
                f"{mine} AND messageId IN (SELECT messageId FROM main.roomChanges ORDER BY rowid DESC LIMIT {KEPT_DIFFS})")
    if len(connection.execute("PRAGMA main.foreign_key_check").fetchall()) != broken:
        raise Refused("The restored rows do not fit together. Nothing was written.")
    after = connection.execute("SELECT COUNT(*) FROM main.roomMessages").fetchone()[0]
    if after != before + len(chosen):
        raise Refused("The number of messages is not as expected. Nothing was written.")
    connection.execute("DROP TABLE temp.back")
    return {"before": before, "counts": counts, "skipped": skipped, "settled": settled}


def report(result, wrote):
    print("Restored:" if wrote else "Would be restored (nothing was written):")
    for table, count in result["counts"].items():
        if count or table == "roomMessages":
            print(f"  {table}: {count}")
    print(f"Messages before: {result['before']}, after: {result['before'] + result['counts']['roomMessages']}")
    print(f"Unfinished ones that are marked as over: {result['settled']}")
    for why, count in sorted(result["skipped"].items()):
        print(f"Left out, {why}: {count}")


@contextmanager
def host_stopped(database):
    """Holds the lock a Host needs, so that none runs and none starts."""
    with open(database.parent / "runtime-owner.lock", "a+b") as lock:
        try:
            if os.name == "nt":
                import msvcrt
                lock.seek(0)
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            raise Refused("A Host uses this database. Stop it first.") from None
        try:
            yield
        finally:
            if os.name == "nt":
                lock.seek(0)
                msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, 1)


def read_only(path):
    return sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True, isolation_level=None)


@contextmanager
def private_copy(path):
    """Opening a database may write beside it, so a backup is never opened."""
    with tempfile.TemporaryDirectory(prefix="alera-room-restore-") as folder:
        copy = Path(folder) / "backup.sqlite"
        shutil.copyfile(path, copy)
        log = Path(f"{path}-wal")
        if log.is_file() and log.stat().st_size:
            shutil.copyfile(log, f"{copy}-wal")
        check(copy)
        yield copy


def check(path):
    with closing(sqlite3.connect(path)) as connection:
        if connection.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
            raise Refused(f"{path.name} is damaged.")


def save(connection, database):
    """A complete copy beside the database, which is checked before use."""
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    target = database.with_name(f"{database.stem}.before-room-restore-{stamp}{database.suffix}")
    with closing(sqlite3.connect(target)) as copy:
        connection.backup(copy)
        # One file is easier to keep than three.
        copy.execute("PRAGMA journal_mode=DELETE")
    check(target)
    return target


def run(arguments):
    database = Path(arguments.database).resolve(strict=True)
    source = Path(arguments.source or arguments.undo).resolve(strict=True)
    if database.samefile(source):
        raise Refused("The database and the backup are the same file.")
    now = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"
    with private_copy(source) as backup:
        if arguments.undo:
            with host_stopped(database), closing(sqlite3.connect(database, isolation_level=None)) as connection:
                saved = save(connection, database)
                with closing(sqlite3.connect(backup)) as wanted:
                    if "roomMessages" not in tables(wanted, "main"):
                        raise Refused("That is no database of a Host.")
                    wanted.backup(connection)
            print(f"The database is as it was in {source}. What it held until now is in {saved}")
            return
        if not arguments.write:
            with closing(sqlite3.connect(":memory:", isolation_level=None)) as connection:
                with closing(read_only(database)) as live:
                    live.backup(connection)
                report(attached(connection, backup, now), False)
            return
        with host_stopped(database), closing(sqlite3.connect(database, isolation_level=None)) as connection:
            saved = save(connection, database)
            print(f"Saved before: {saved}")
            report(attached(connection, backup, now), True)


def attached(connection, backup, now):
    connection.execute("PRAGMA foreign_keys=ON")
    connection.execute("ATTACH ? AS old", (str(backup),))
    connection.execute("BEGIN EXCLUSIVE")
    try:
        result = restore(connection, now)
        connection.execute("COMMIT")
        return result
    except BaseException:
        if connection.in_transaction:
            connection.execute("ROLLBACK")
        raise


def main():
    parser = argparse.ArgumentParser(description="Puts messages of the group chat back from a backup.")
    parser.add_argument("--database", required=True, help="runtime.sqlite of the Host")
    given = parser.add_mutually_exclusive_group(required=True)
    given.add_argument("--from", dest="source", help="runtime.sqlite of a backup, which is only read")
    given.add_argument("--undo", help="a database this tool saved, which replaces the present one")
    parser.add_argument("--write", action="store_true", help="add the messages instead of counting them")
    arguments = parser.parse_args()
    try:
        run(arguments)
    except (Refused, OSError, sqlite3.Error) as error:
        sys.exit(f"Stopped: {error}")


if __name__ == "__main__":
    main()
