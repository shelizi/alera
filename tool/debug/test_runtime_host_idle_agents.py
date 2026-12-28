"""Windows test: Agents that were idle when the Host was replaced take messages.

Usage:
  python tool/debug/test_runtime_host_idle_agents.py OLD_ALERA_EXE [NEW_ALERA_EXE]

Both must be built with --features isolated-host-conformance. The Agents are
copies of cmd.exe named claude.exe with invented Hooks and transcripts, so no
real Agent, account or installed Alera profile is used.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.parse
import urllib.request
import uuid

os.environ["ALERA_TEST_ISOLATED_HOST"] = "1"
from test_runtime_host_worker_recovery import Host, now_iso, worker_record

REAL_SETTINGS = Path.home() / ".claude" / "settings.json"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else None


def wait_for(what, check, seconds=20):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = check()
        if value:
            return value
        time.sleep(0.25)
    raise AssertionError(f"timed out: {what}")


class Agents:
    def __init__(self, root):
        self.root = root
        self.runtime = root / "runtime"
        self.work = root / "work"
        self.work.mkdir()
        self.account = root / "account"
        self.projects = self.account / "projects" / "work"
        self.projects.mkdir(parents=True)
        self.program = root / "claude.exe"
        shutil.copyfile(os.environ.get("ComSpec", "cmd.exe"), self.program)
        self.native = {}

    def configure(self, exe):
        Host(exe, self.runtime).kill()
        settings = {
            "settings.agents.agentStatusHooks": {"claude": True},
            "settings.agents.quotas": {
                "enabledProviders": [], "claudeDefaultEnabled": False,
                "claudeProfiles": [{"alias": "Test", "profile": str(self.account)}],
                "historySync": {"mode": "separate"},
            },
        }
        with sqlite3.connect(self.runtime / "runtime.sqlite") as database:
            for key, value in settings.items():
                database.execute(
                    "INSERT OR REPLACE INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,?)",
                    (key, json.dumps(value), now_iso()))
        database.close()

    def transcript(self, tab, *records):
        native = self.native.setdefault(tab, str(uuid.uuid4()))
        path = self.projects / f"{native}.jsonl"
        with path.open("a", encoding="utf-8") as file:
            for kind, message in records:
                file.write(json.dumps({
                    "type": kind, "sessionId": native, "cwd": str(self.work),
                    "uuid": str(uuid.uuid4()), "timestamp": now_iso(),
                    "message": {"role": kind, **message}}) + "\n")
        return path

    def hook(self, tab, name, **more):
        endpoint = (self.runtime / "agent-hooks" / "endpoint.cmd").read_text(encoding="utf-8")
        values = dict(line.replace("set ", "", 1).replace('"', "").split("=", 1)
                      for line in endpoint.splitlines() if "=" in line)
        values = {key.strip(): value.strip() for key, value in values.items()}
        path = self.projects / f"{self.native[tab]}.jsonl"
        payload = {"hook_event_name": name, "session_id": self.native[tab],
                   "transcript_path": str(path), "cwd": str(self.work), **more}
        body = urllib.parse.urlencode({
            "terminalSessionId": tab, "workspaceId": "w", "tabId": tab,
            "hookEventName": name, "version": "1", "payload": json.dumps(payload)}).encode()
        request = urllib.request.Request(
            f"http://127.0.0.1:{values['ALERA_AGENT_HOOK_PORT']}/hook/claude", body,
            {"X-Alera-Agent-Hook-Token": values["ALERA_AGENT_HOOK_TOKEN"],
             "Content-Type": "application/x-www-form-urlencoded"})
        urllib.request.urlopen(request, timeout=5).read()


def write(host, tab, text):
    import base64
    host.request("write", {"sessionId": tab, "dataBase64": base64.b64encode(text.encode()).decode()})


def screen(host, tab):
    return host.request("terminal.read", {"sessionId": tab, "maxBytes": 16384}).get("text", "")


def items(host):
    return {item["tabId"]: item for item in host.request("orchestration.terminals", {})["items"]}


def main():
    if sys.platform != "win32" or len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    old, new = Path(sys.argv[1]).resolve(), Path(sys.argv[-1]).resolve()
    before = digest(REAL_SETTINGS)
    # All but `idle` are in the group chat before the Host is replaced.
    tabs = ("told", "idle", "asks", "left")
    records, hosts = [], []
    with tempfile.TemporaryDirectory(prefix="alera-idle-agents-", ignore_cleanup_errors=True) as root:
        root = Path(root).resolve()
        agents = Agents(root)
        try:
            agents.configure(old)
            host = Host(old, agents.runtime)
            hosts.append(host)
            at = now_iso()
            host.request("project.upsert", {
                "id": "p", "name": "Test", "repoPath": str(agents.work), "kind": "folder",
                "createdAt": at, "updatedAt": at})
            host.request("workspace.upsert", {
                "id": "w", "instanceId": "w", "hostId": "local", "projectId": "p", "name": "Test",
                "branch": None, "path": str(agents.work), "createdAt": at, "updatedAt": at,
                "kind": "main", "status": "active", "sourceBranch": None,
                "reusesExistingBranch": False, "parentWorkspaceId": None})
            for tab in tabs:
                host.request("tab.upsert", {
                    "id": tab, "workspaceId": "w", "kind": "terminal", "title": tab,
                    "createdAt": at, "updatedAt": at,
                    "payload": {"spawnOnCreate": False, "terminalSessionId": tab}})
                host.request("createOrAttach", {
                    "sessionId": tab, "workspaceId": "w", "tabId": tab,
                    "workingDirectory": str(agents.work), "cols": 100, "rows": 24,
                    "launch": {"label": "cmd", "shell": os.environ.get("ComSpec", "cmd.exe"),
                               "arguments": ["/Q", "/K"], "environment": dict(os.environ)}})
                records.append(worker_record(agents.runtime, tab))
                write(host, tab, f"{agents.program} /Q /K prompt AGENT$G\r")
                wait_for("the Agent starts", lambda: "AGENT>" in screen(host, tab))
                agents.transcript(tab, ("user", {"content": "Fix CI"}))
                agents.hook(tab, "UserPromptSubmit", prompt="Fix CI")
                agents.transcript(tab, ("assistant", {
                    "stop_reason": "end_turn", "content": [{"type": "text", "text": "Fixed"}]}))
                agents.hook(tab, "Stop", last_assistant_message="Fixed")
            wait_for("all Agents are done", lambda: all(
                items(host)[tab].get("agentState") == "done" for tab in tabs))
            for tab in ("told", "asks", "left"):
                host.request("managementAgent.followRoomAgent", {"workspaceId": "w", "tabId": tab})
            agents.transcript("asks", ("user", {"content": "Delete it"}), ("assistant", {
                "stop_reason": "tool_use",
                "content": [{"type": "tool_use", "id": "t", "name": "Bash", "input": {}}]}))
            agents.hook("asks", "UserPromptSubmit", prompt="Delete it")
            agents.hook("asks", "PermissionRequest", tool_name="Bash", tool_input={"command": "rm"})
            wait_for("one Agent asks", lambda: items(host)["asks"].get("agentState") == "waiting")
            # It ends without saying so, which leaves the plain shell.
            write(host, "left", "exit\r")
            time.sleep(1)

            host.kill()
            time.sleep(1)
            host = Host(new, agents.runtime)
            hosts.append(host)
            agent = lambda tab: items(host).get(tab, {}).get("agentState")
            wait_for("the idle Agents are known again",
                     lambda: agent("told") == "done" and agent("idle") == "done")
            assert agent("asks") is None and agent("left") is None, "an Agent was invented"
            joined = host.request("managementAgent.followRoomAgent", {"workspaceId": "w", "tabId": "idle"})
            assert joined, "an idle Agent could not be added to the chat"
            page = host.request("managementAgent.roomMessages", {"projectId": "p"})
            work = {item["tabId"]: item["id"] for item in page["assignments"]}
            for tab in tabs:
                try:
                    host.request("managementAgent.postRoomMessage", {
                        "messageId": str(uuid.uuid4()), "projectId": "p", "text": f"HELLO_{tab}",
                        "target": {"kind": "assignment", "id": work[tab]}})
                except (AssertionError, KeyError):
                    assert tab in ("asks", "left"), f"{tab} cannot be told"
            for tab in ("told", "idle"):
                wait_for(f"{tab} gets its message", lambda: f"HELLO_{tab}" in screen(host, tab))
            time.sleep(2)
            for tab in ("asks", "left"):
                assert "HELLO" not in screen(host, tab), f"typed into {tab}"
            assert digest(REAL_SETTINGS) == before, "the settings of the user changed"
            print("PASS: idle Agents took a message at once; the one that asks and the plain shell got none")
        finally:
            for host in reversed(hosts):
                host.kill()
            for record in records:
                pid = int(record["workerPid"])
                known = str(old).replace("'", "''")
                subprocess.run(["pwsh", "-NoProfile", "-Command",
                    f"$p = Get-CimInstance Win32_Process -Filter 'ProcessId={pid}'; "
                    f"if ($p -and $p.ExecutablePath -eq '{known}' -and "
                    "$p.CommandLine -like '*__alera-terminal-pty-worker*') "
                    f"{{ Stop-Process -Id {pid} -Force }}"],
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20)
            time.sleep(1)


if __name__ == "__main__":
    main()
