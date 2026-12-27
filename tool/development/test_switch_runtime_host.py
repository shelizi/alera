"""Isolated test of switch_runtime_host.ps1: switches a private test Host.

Usage: python tool/development/test_switch_runtime_host.py OLD_ALERA_EXE NEW_BUILD_FOLDER [FAULTY_BUILD_FOLDER]

A faulty build is one that types startup commands into surviving terminals; the
script must refuse it. Both builds must know how to keep Bots; a build that does
not is made from the new one.
"""
import base64
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "debug"))
import test_runtime_host_bot_recovery as bots  # noqa: E402
import test_runtime_host_worker_recovery as recovery  # noqa: E402


def processes(runtime):
    """Ids of the Hosts and supervisors that serve only this test folder."""
    query = (
        "Get-CimInstance Win32_Process -Filter \"Name='alera.exe'\" | Where-Object "
        "{ $_.CommandLine -match ' runtime-host' -and $_.CommandLine.Contains($env:TEST_RUNTIME) }"
        " | ForEach-Object { $_.ProcessId }"
    )
    out = subprocess.run(
        ["pwsh", "-NoProfile", "-Command", query], capture_output=True, text=True,
        env={**os.environ, "TEST_RUNTIME": str(runtime)}, timeout=30,
    ).stdout
    return [int(line) for line in out.split()]


def switch(runtime, build, backups, *extra):
    result = subprocess.run(
        ["pwsh", "-NoProfile", "-File", str(Path(__file__).with_name("switch_runtime_host.ps1")),
         "-NewBuild", build, "-RuntimeDir", str(runtime), "-BackupRoot", str(backups),
         "-HostOnly", *extra],
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120,
    )
    print(ascii(result.stderr) if result.stderr else "", result.stdout, sep="\n")
    if "-Apply" in extra and result.returncode == 0:
        assert "2 terminals kept, 2 reconnected" in result.stdout, "a terminal was not reconnected"
    return result.returncode, result.stdout + result.stderr


def without_bots(build, folder):
    """The same build under another name for its Workers, as if it had none."""
    exe = folder / "resources" / "alera" / "alera.exe"
    exe.parent.mkdir(parents=True)
    content = (Path(build) / "resources" / "alera" / "alera.exe").read_bytes()
    exe.write_bytes(content.replace(b"__alera-bot-worker", b"__alera-other-work"))
    return str(folder)


def main():
    sys.stdout.reconfigure(errors="replace")
    # A test Host would edit the real agent hook settings, wherever its data is.
    settings = [path for path in (Path.home() / ".claude/settings.json",
                                  Path.home() / ".gemini/config/hooks.json") if path.exists()]
    before = {path: (path.stat().st_mode, path.read_bytes()) for path in settings}
    for path in settings:
        path.chmod(0o444)
    try:
        run_test()
    finally:
        for path, (mode, content) in before.items():
            path.chmod(mode)
            if path.read_bytes() != content:
                print(f"WARNING: {path} changed during the test")


def keeps_terminals(runtime, records):
    for tab, before in records.items():
        after = recovery.worker_record(runtime, tab)
        assert all(after[key] == before[key] for key in ("workerPid", "shellPid")), tab


def run_test():
    old, build = Path(sys.argv[1]).resolve(), sys.argv[2]
    with tempfile.TemporaryDirectory(prefix="alera-switch-test-", ignore_cleanup_errors=True) as temporary:
        root = Path(temporary).resolve()
        bot = bots.prepare(root)
        runtime = bot.runtime
        stamp = recovery.now_iso()
        host = recovery.Host(old, runtime)
        records = {}
        try:
            host.request("project.upsert", {
                "id": "project", "name": "Switch test", "repoPath": str(root), "kind": "folder",
                "createdAt": stamp, "updatedAt": stamp,
            })
            host.request("workspace.upsert", {
                "id": "workspace", "instanceId": "workspace", "hostId": "local",
                "projectId": "project", "name": "Switch test", "branch": None,
                "path": str(root), "createdAt": stamp, "updatedAt": stamp,
                "kind": "main", "status": "active", "sourceBranch": None,
                "reusesExistingBranch": False, "parentWorkspaceId": None,
            })
            for tab in ("switch-test-one", "switch-test-two"):
                host.request("tab.upsert", {
                    "id": tab, "workspaceId": "workspace", "kind": "terminal", "title": tab,
                    "createdAt": stamp, "updatedAt": stamp,
                    "payload": {"spawnOnCreate": False},
                })
                host.request("createOrAttach", {
                    "sessionId": tab, "workspaceId": "workspace", "tabId": tab,
                    "workingDirectory": str(root), "cols": 80, "rows": 24,
                    "launch": {"label": "cmd", "shell": os.environ["ComSpec"],
                               "arguments": ["/Q", "/K"], "environment": dict(os.environ)},
                })
                records[tab] = recovery.worker_record(runtime, tab)
            host.request("write", {
                "sessionId": "switch-test-one",
                "dataBase64": base64.b64encode(b"ping -n 200 127.0.0.1 >nul\r").decode(),
            })
            bot.host = host
            bots.configure(bot, False)
            bot.open()
            before_switch = bot.record()
            time.sleep(1)

            assert switch(runtime, build, root / "backups")[0] == 0, "the check failed"
            assert host.child.poll() is None, "a check without -Apply ended the Host"
            for faulty in sys.argv[3:]:
                assert switch(runtime, faulty, root / "backups")[0] != 0, "a faulty build was accepted"
                assert host.child.poll() is None, "refusing a build ended the Host"
            code, output = switch(runtime, build, root / "backups", "-Apply")
            assert code == 0, "the switch failed"
            assert "1 Bot conversations kept" in output, "the Bot was not kept"
            now = bot.record()
            assert all(now[key] == before_switch[key] for key in ("workerPid", "programPid")), now
            assert host.child.poll() is not None, "the old Host is still running"
            keeps_terminals(runtime, records)

            older = without_bots(build, root / "older")
            code, output = switch(runtime, older, root / "backups", "-Apply")
            assert code == 0, "the switch to a build without Bots failed"
            assert "cannot take over Bots" in output, "nothing was said about the Bot"
            assert not bots.alive(now["workerPid"]), "two programs could write to one conversation"
            keeps_terminals(runtime, records)
            assert list((root / "backups").glob("*/runtime.sqlite")), "no database backup"
            print("PASS: the check changed nothing and the switch kept both terminals and the Bot")
        finally:
            host.kill()
            for pid in processes(runtime) + [r["workerPid"] for r in records.values()]:
                subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True)
            subprocess.run([str(old), "__alera-stop-bot-workers", str(runtime)], capture_output=True, timeout=60)
            time.sleep(1)


if __name__ == "__main__":
    main()
