"""Live check of Bot workers with the installed Claude and Codex. Uses their quota.

Usage:
  python tool/debug/test_bot_dispatch_live.py HOST_EXE EMPTY_RUNTIME_DIR PROJECT_DIR [BOT_PROVIDER]

HOST_EXE must be built with the alera-cli feature `isolated-host-conformance`.
The script sets ALERA_TEST_ISOLATED_HOST=1, so this Host never edits the agent
settings of the user. The hooks that the installed Alera already put there find
the test Host through the environment. PROJECT_DIR must be a new folder inside
a repository that Claude already trusts; the script never answers that question.

Covers: a Bot starts one worker per Agent, no app is connected while they
report, the Bot wakes, checks and accepts, and a killed Host keeps a worker.
"""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_runtime_host_worker_recovery as recovery  # noqa: E402

START = time.monotonic()
KEPT_ONLY_BY_WORK = ("--empty-shutdown-delay-seconds", "10",
                     "--detached-session-shutdown-delay-seconds", "10")
OPEN = ("preparing", "running", "needsInput", "uncertain")


def say(text):
    print(f"[{time.monotonic() - START:6.1f}s] {text}", flush=True)


def clean_environment():
    for name in list(os.environ):
        if name.startswith(("ALERA_", "CLAUDE", "CODEX_", "GROK_")):
            del os.environ[name]
    os.environ["ALERA_TEST_ISOLATED_HOST"] = "1"


class Live:
    def __init__(self, exe, runtime, project, provider):
        self.exe, self.runtime, self.project = exe, runtime, project
        self.provider = provider
        self.bot, self.chat = str(uuid.uuid4()), str(uuid.uuid4())
        self.host = None
        self.seen = 0

    def call(self, method, payload):
        return self.host.request("managementAgent." + method, payload)

    def start_host(self):
        # Any other Host rewrites the agent settings of the user.
        if b"ALERA_TEST_ISOLATED_HOST" not in self.exe.read_bytes():
            raise SystemExit(f"{self.exe} was built without isolated-host-conformance.")
        self.host = recovery.Host(self.exe, self.runtime, KEPT_ONLY_BY_WORK)

    def reconnect(self):
        """A new app client of the running Host."""
        host = self.host
        record = json.loads(host.control.read_text(encoding="utf-8"))
        host.socket = recovery.socket.create_connection(("127.0.0.1", record["port"]), 10)
        host.socket.settimeout(55)
        host.reader = host.socket.makefile("rb")
        host.writer = host.socket.makefile("wb")
        host.request("hello", {"protocolVersion": record["protocolVersion"],
                               "token": host.token, "clientKind": "app"})

    def disconnect(self):
        self.host.reader.close()
        self.host.writer.close()
        self.host.socket.close()

    def prepare(self):
        now = recovery.now_iso()
        request = self.host.request
        request("runtimeSettings.update",
                {"agentStatusHooks": {"claude": True, "codex": True}})
        self.profiles = {}
        for name in ("claude-work", "codex-work"):
            path = self.project / name
            path.mkdir(parents=True)
            # Claude keeps its trust per repository, so its folder has none.
            kind = "folder"
            if name == "codex-work":
                kind = "gitRepository"
                subprocess.run(["git", "init", "-q", str(path)], check=True)
            (path / "readme.md").write_text("# Scratch\n", encoding="utf-8")
            project, workspace = f"project-{name}", f"workspace-{name}"
            request("project.upsert", {"id": project, "name": name, "repoPath": str(path),
                                       "kind": kind, "createdAt": now, "updatedAt": now})
            request("workspace.upsert", {
                "id": workspace, "instanceId": str(uuid.uuid4()), "hostId": "local",
                "projectId": project, "name": name, "branch": None, "path": str(path),
                "createdAt": now, "updatedAt": now, "kind": "main", "status": "active",
                "sourceBranch": None, "reusesExistingBranch": False,
                "parentWorkspaceId": None})
        for agent, command in (
            ("claude", "claude --model haiku --permission-mode acceptEdits "
                       "--allowedTools PowerShell Bash"),
            # The folder is new and only this script writes to it, so it is
            # trusted for this one launch instead of in the user's settings.
            ("codex", "codex -s workspace-write -a never -c model_reasoning_effort=low "
                      f"-c projects.{str(self.project / 'codex-work').lower()}"
                      ".trust_level=trusted"),
        ):
            self.profiles[agent] = request("agentProfile.upsert", {
                "name": f"{agent.title()} Worker", "agentType": agent,
                "command": command})["id"]
        known = self.call("bots", {})
        self.call("saveBots", {"expectedRevision": known["revision"], "bots": [{
            "id": self.bot, "name": "Live Check", "archived": False, "sessionIds": [],
            "purpose": "You hand small tasks to workers and check their results.",
            "sharesPurpose": True}]})
        self.call("createBotSession", {"botId": self.bot, "managementSessionId": self.chat,
                                       "provider": self.provider, "title": "Live"})

    def status(self):
        """The chat, after its open permission requests are allowed once."""
        live = self.call("sessionStatus", {"managementSessionId": self.chat})["live"] or {}
        for item in live.get("permissions") or []:
            if item["submitted"]:
                continue
            title = item["params"].get("toolCall", {}).get("title")
            option = next(o for o in item["params"]["options"] if o["kind"] == "allow_once")
            say(f"allow once: {title}")
            self.call("permission", {
                "managementSessionId": self.chat, "generation": live["generation"],
                "turnId": live["turnId"], "permissionKey": item["key"],
                "optionId": option["optionId"]})
        return live

    def ask(self, text):
        if self.status().get("phase") != "ready":
            self.call("startSession", {"managementSessionId": self.chat})
        live = self.until("the Bot is ready", 120, lambda: self.ready())
        self.call("prompt", {"managementSessionId": self.chat,
                             "generation": live["generation"], "text": text})

    def ready(self):
        live = self.status()
        if live.get("phase") in ("failed", "stopped"):
            raise AssertionError(f"the Bot stopped: {live.get('error')}")
        return live if live.get("phase") == "ready" else None

    def skip_hook_review(self, seconds):
        """Codex may first ask about hooks that are not trusted yet, which is
        up to the user, so this one session continues without those."""
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            for item in self.work()["assignments"]:
                if item["agentType"] != "codex" or not item.get("sessionId"):
                    continue
                session = item["sessionId"]
                read = self.host.request("terminal.read", {
                    "sessionId": session, "maxBytes": 8192})
                if "hooks are new or changed" in read.get("text", ""):
                    self.host.request("write", {
                        "sessionId": session, "dataBase64": base64.b64encode(b"3").decode()})
                    say("Codex continues without the untrusted hooks")
                    return
            time.sleep(1)

    def work(self):
        return self.call("botWork", {"botId": self.bot})

    def until(self, what, seconds, check):
        deadline = time.monotonic() + seconds
        shown = None
        while time.monotonic() < deadline:
            self.follow()
            states = [(a["title"] or a["workspaceName"], a["state"])
                      for a in self.work()["assignments"]]
            if states != shown:
                shown = states
                say(f"workers: {states}")
            result = check()
            if result:
                say(f"OK: {what}")
                return result
            time.sleep(1)
        self.dump()
        raise TimeoutError(what)

    def follow(self):
        """Prints what is new in the saved conversation."""
        while True:
            page = self.call("sessionHistory", {"managementSessionId": self.chat,
                                                "afterSequence": self.seen, "limit": 128})
            items = page.get("items") or page.get("events") or []
            if not items:
                return
            for item in items:
                self.seen = max(self.seen, item["sequence"])
                event = item.get("event") or item.get("value") or item
                kind = event.get("kind")
                update = event.get("update") or {}
                if kind == "userPrompt":
                    say(f"> {event.get('origin', 'user')}: {event['text'][:900]}")
                elif update.get("sessionUpdate") == "tool_call":
                    say(f"  tool {update.get('title')}")
                elif update.get("sessionUpdate") == "agent_message_chunk":
                    print(update["content"].get("text", ""), end="", flush=True)
                elif kind not in ("update", None):
                    say(f"  {kind} {event.get('status') or event.get('stopReason') or ''}")

    def dump(self):
        for item in self.work()["assignments"]:
            say(json.dumps({k: v for k, v in item.items() if v}, ensure_ascii=False))
            if item.get("sessionId"):
                read = self.host.request("terminal.read", {
                    "sessionId": item["sessionId"], "maxBytes": 6000})
                print(read.get("text", "")[-3000:].encode("ascii", "replace").decode())

    def settled(self):
        items = self.work()["assignments"]
        done = items and all(a["state"] == "accepted" for a in items)
        return done and self.ready()

    def run(self):
        self.start_host()
        self.prepare()
        say(f"Bot: {self.provider}")
        self.ask(
            "Use alera.propose_worker twice, then end your turn without waiting.\n"
            f"1. Workspace workspace-claude-work, profile {self.profiles['claude']}, title 'Claude file', "
            "task: Create hello.txt with exactly the text claude-ok, then say in one sentence "
            "what you did.\n"
            f"2. Workspace workspace-codex-work, profile {self.profiles['codex']}, title 'Codex file', "
            "task: Create hello.txt with exactly the text codex-ok, then say in one sentence "
            "what you did.\n"
            f"When a worker reports later, read its hello.txt below {self.project} yourself "
            "and accept the assignment if the text is right.")
        self.until("both workers were started", 180,
                   lambda: len(self.work()["assignments"]) == 2 and self.ready())
        self.skip_hook_review(20)
        say("the app closes for 45 seconds")
        self.disconnect()
        time.sleep(45)
        assert self.host.child.poll() is None, "the Host ended with open work"
        self.reconnect()
        self.until("the Bot was woken and accepted both", 240, self.settled)
        prompts = self.work()["wakesToday"]
        say(f"automatic turns so far: {prompts}")

        self.ask(
            "Start one more worker with alera.propose_worker and end your turn: workspace "
            f"workspace-claude-work, profile {self.profiles['claude']}, title 'Slow file', task: Run the "
            "command `ping -n 45 127.0.0.1` in the foreground, then create slow.txt with "
            "exactly the text slow-ok and say in one sentence what you did. Check and accept "
            "it as before when it reports.")
        slow = lambda: next((a for a in self.work()["assignments"]
                             if a["title"] == "Slow file"), None)
        self.until("the slow worker runs", 150,
                   lambda: (slow() or {}).get("state") == "running" and self.ready())
        time.sleep(12)
        before = slow()
        assert before["state"] == "running", before["state"]
        say("the Host is killed")
        self.host.kill()
        time.sleep(1)
        self.start_host()
        after = slow()
        say(f"after the restart: {after['state']} {after.get('lastError') or ''}")
        assert after["sessionId"] == before["sessionId"]
        assert after["state"] in ("running", "reported"), after
        self.until("the Bot heard of it after the restart and accepted it", 240, self.settled)
        for name, text in (("claude-work/hello.txt", "claude-ok"),
                           ("codex-work/hello.txt", "codex-ok"),
                           ("claude-work/slow.txt", "slow-ok")):
            assert (self.project / name).read_text(encoding="utf-8").strip() == text, name
        say(f"PASS, automatic turns: {self.work()['wakesToday']}")

    def stop(self):
        if self.host is None:
            return
        try:
            self.host.request("host.shutdown", {"force": True})
            self.host.child.wait(timeout=30)
        except Exception as error:  # the Host may already be gone
            say(f"shutdown: {error}")
        self.host.kill()


def main():
    if sys.platform != "win32" or len(sys.argv) not in (4, 5):
        raise SystemExit(__doc__)
    exe, runtime, project = (Path(a).resolve() for a in sys.argv[1:4])
    if project.exists() or (runtime.exists() and any(runtime.iterdir())):
        raise SystemExit("Both folders must be new.")
    runtime.mkdir(parents=True, exist_ok=True)
    clean_environment()
    live = Live(exe, runtime, project, sys.argv[4] if len(sys.argv) == 5 else "claude")
    try:
        live.run()
    except BaseException:
        try:
            live.dump()
        except Exception as error:
            say(f"no details: {error}")
        raise
    finally:
        live.stop()


if __name__ == "__main__":
    main()
