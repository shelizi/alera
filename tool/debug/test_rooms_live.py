"""Live check of group chats with the installed Claude and Codex. Uses their quota.

Usage:
  python tool/debug/test_rooms_live.py HOST_EXE EMPTY_RUNTIME_DIR PROJECT_DIR

The rules for the arguments are those of test_bot_dispatch_live.py.

Covers, for Claude and Codex: a person starts an Agent from the group, its
report answers the message, a further message is answered too, and Send Now
interrupts a long command. Then a Bot answers a message in the group.
"""
from pathlib import Path
import sys
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_bot_dispatch_live import Live, clean_environment, say  # noqa: E402

AGENTS = ("claude", "codex")


class Rooms(Live):
    def room(self, agent):
        return self.call("roomMessages", {"projectId": f"project-{agent}-work"})

    def message(self, agent, wanted):
        return next(m for m in self.room(agent)["messages"] if m["id"] == wanted)

    def tell(self, agent, text, method="postRoomMessage", **more):
        wanted = str(uuid.uuid4())
        self.call(method, {"messageId": wanted, "projectId": f"project-{agent}-work",
                           "text": text, **more})
        return wanted

    def wait(self, what, seconds, check):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            result = check()
            if result:
                say(f"OK: {what}")
                return result
            time.sleep(1)
        raise TimeoutError(what)

    def answered(self, agent, wanted):
        message = self.message(agent, wanted)
        if message["delivery"] in ("failed", "uncertain", "cancelled"):
            raise AssertionError(f"{message['delivery']}: {message.get('problem')}")
        return message["delivery"] == "answered"

    def file(self, agent, name):
        path = self.project / f"{agent}-work" / name
        return path.read_text(encoding="utf-8").strip() if path.exists() else None

    def work(self):
        """The workers of both groups, which the inherited helpers look at."""
        return {"assignments": [item for agent in AGENTS
                                for item in self.room(agent)["assignments"]]}

    def dump(self):
        super().dump()
        for agent in AGENTS:
            for message in self.room(agent)["messages"]:
                say(f"{agent}: {message['author']} {message.get('event') or ''} "
                    f"{message.get('delivery') or ''} {message['text'][:200]!r}")

    def run(self):
        self.start_host()
        self.prepare()
        first = {agent: self.tell(
            agent, f"Create hello.txt with exactly the text {agent}-ok, then say in one "
            "sentence what you did.", "startRoomWorker",
            workspaceId=f"workspace-{agent}-work", profileId=self.profiles[agent])
            for agent in AGENTS}
        self.skip_hook_review(20)
        for agent in AGENTS:
            self.wait(f"{agent} reported to its group", 180,
                      lambda: self.answered(agent, first[agent]))
            assert self.file(agent, "hello.txt") == f"{agent}-ok", agent
            worker = {"kind": "assignment",
                      "id": self.message(agent, first[agent])["target"]["id"]}
            slow = self.tell(agent, "Run the command `ping -n 90 127.0.0.1` in the foreground, "
                             "then create slow.txt with the text late.", target=worker)
            self.wait(f"{agent} works on the slow command", 60,
                      lambda: self.message(agent, slow)["delivery"] == "delivered"
                      and self.room(agent)["assignments"][0]["state"] == "running")
            time.sleep(12)
            urgent = self.tell(agent, "Forget that command. Create now.txt with exactly the text "
                               "now-ok, then say in one sentence what you did.", target=worker)
            assert self.message(agent, urgent)["delivery"] == "queued"
            asked = time.monotonic()
            self.call("sendRoomMessageNow", {"messageId": urgent})
            self.wait(f"{agent} answered the urgent message", 75,
                      lambda: self.answered(agent, urgent))
            say(f"{agent} needed {time.monotonic() - asked:.0f} s after Send Now")
            assert self.file(agent, "now.txt") == "now-ok", agent
            assert self.file(agent, "slow.txt") is None, "the command was not interrupted"
            self.call("acceptAssignment", {"assignmentId": worker["id"],
                                           "evidence": "now.txt is right"})
        asked = self.tell("claude", "Answer with the single word present and use no tools.",
                          target={"kind": "bot", "id": self.bot})
        self.wait("the Bot answered in the group", 150,
                  lambda: self.answered("claude", asked))
        reply = self.room("claude")["messages"][-1]
        assert reply["replyTo"] == asked and "present" in reply["text"].lower(), reply
        say("PASS")


def main():
    if sys.platform != "win32" or len(sys.argv) != 4:
        raise SystemExit(__doc__)
    exe, runtime, project = (Path(a).resolve() for a in sys.argv[1:])
    if project.exists() or (runtime.exists() and any(runtime.iterdir())):
        raise SystemExit("Both folders must be new.")
    runtime.mkdir(parents=True, exist_ok=True)
    clean_environment()
    live = Rooms(exe, runtime, project, "claude")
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
