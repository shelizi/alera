"""Windows test: hooks of Claude that something removed come back, in a home of
its own. The settings of the user are only compared, never changed.

Usage: python tool/debug/test_agent_hook_restore.py ALERA_EXE

Build it with --features isolated-host-conformance. The Agent is a copy of
cmd.exe named claude.exe, so no account is used. Takes about 70 seconds.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from test_runtime_host_idle_agents import Agents, digest, screen, wait_for, write
from test_runtime_host_worker_recovery import Host, now_iso, worker_record

MANAGED = "alera-runtime-agent-hook"
REAL = [Path.home() / name for name in (
    ".claude/settings.json", ".codex/hooks.json", ".codex/config.toml", ".copilot/hooks/alera.json")]


def main():
    exe = Path(sys.argv[1]).resolve()
    before = [digest(path) for path in REAL]
    with tempfile.TemporaryDirectory(prefix="alera-hook-restore-", ignore_cleanup_errors=True) as root:
        root = Path(root).resolve()
        home = root / "home"
        settings = home / ".claude" / "settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text('{"language":"mine"}', encoding="utf-8")
        os.environ["ALERA_TEST_HOME"] = str(home)
        os.environ["ALERA_HOST_LOG"] = "warn"
        for name in ("CLAUDE_CONFIG_DIR", "CODEX_HOME", "COPILOT_HOME", "GROK_HOME"):
            os.environ.pop(name, None)
        agents, host, record = Agents(root), None, None
        try:
            agents.configure(exe)
            host = Host(exe, agents.runtime)
            wait_for("the hooks are installed", lambda: MANAGED in settings.read_text(encoding="utf-8"))
            at = now_iso()
            host.request("project.upsert", {
                "id": "p", "name": "Test", "repoPath": str(agents.work), "kind": "folder",
                "createdAt": at, "updatedAt": at})
            host.request("workspace.upsert", {
                "id": "w", "instanceId": "w", "hostId": "local", "projectId": "p", "name": "Test",
                "branch": None, "path": str(agents.work), "createdAt": at, "updatedAt": at,
                "kind": "main", "status": "active", "sourceBranch": None,
                "reusesExistingBranch": False, "parentWorkspaceId": None})
            host.request("tab.upsert", {
                "id": "t", "workspaceId": "w", "kind": "terminal", "title": "t",
                "createdAt": at, "updatedAt": at,
                "payload": {"spawnOnCreate": False, "terminalSessionId": "t"}})
            host.request("createOrAttach", {
                "sessionId": "t", "workspaceId": "w", "tabId": "t",
                "workingDirectory": str(agents.work), "cols": 100, "rows": 24,
                "launch": {"label": "cmd", "shell": os.environ.get("ComSpec", "cmd.exe"),
                           "arguments": ["/Q", "/K"], "environment": dict(os.environ)}})
            record = worker_record(agents.runtime, "t")
            write(host, "t", f"{agents.program} /Q /K prompt AGENT$G\r")
            wait_for("the Agent starts", lambda: "AGENT>" in screen(host, "t"))
            agents.transcript("t", ("user", {"content": "Fix CI"}))
            agents.hook("t", "UserPromptSubmit", prompt="Fix CI")
            time.sleep(3)
            settings.write_text('{"language":"mine"}', encoding="utf-8")
            began = time.monotonic()
            wait_for("the hooks come back", lambda: MANAGED in settings.read_text(encoding="utf-8"), 90)
            took = time.monotonic() - began
            assert json.loads(settings.read_text(encoding="utf-8"))["language"] == "mine"
            log = "".join(path.read_text(encoding="utf-8", errors="replace")
                          for path in (agents.runtime / "logs").glob("*.log"))
            assert "removed by another program" in log, "nothing was logged"
            assert [digest(path) for path in REAL] == before, "the settings of the user changed"
            print(f"PASS: the hooks were back after {took:.0f} seconds; the user's own files are untouched")
        finally:
            if host:
                host.kill()
            if record:
                pid = int(record["workerPid"])
                known = str(exe).replace("'", "''")
                subprocess.run(["pwsh", "-NoProfile", "-Command",
                    f"$p = Get-CimInstance Win32_Process -Filter 'ProcessId={pid}'; "
                    f"if ($p -and $p.ExecutablePath -eq '{known}') {{ Stop-Process -Id {pid} -Force }}"],
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20)
            time.sleep(1)


if __name__ == "__main__":
    main()
