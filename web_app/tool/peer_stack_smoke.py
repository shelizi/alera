"""Windows E2E for peer dispatch through a disposable local_stack.mjs."""
import argparse
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import hashlib
import json
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
from threading import Thread
import time
import urllib.request
from uuid import NAMESPACE_URL, uuid4, uuid5

STACK = Path(__file__).with_name("local_stack.mjs")
SIZE = 20 * 1024 * 1024


def require(condition, explanation):
    if not condition:
        raise RuntimeError(explanation)


def wait(label, probe, seconds=30, interval=0.2):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        result = probe()
        if result:
            return result
        time.sleep(interval)
    raise TimeoutError(label)


class RPCError(RuntimeError):
    pass


class Host:
    def __init__(self, run, number):
        self.number = number
        self.home = run / "hosts" / str(number)
        self.runtime = self.home / "runtime"

    def control(self):
        return json.loads((self.runtime / "runtime-host.json").read_text(encoding="utf-8"))

    def call(self, kind, payload=None):
        control = self.control()
        with socket.create_connection(("127.0.0.1", control["port"]), timeout=12) as sock:
            with sock.makefile("rwb") as stream:
                def request(number, method, body):
                    stream.write((json.dumps(dict(id=number, type=method, payload=body)) + "\n").encode())
                    stream.flush()
                    while line := stream.readline():
                        reply = json.loads(line)
                        if reply.get("id") != number:
                            continue
                        if reply["ok"]:
                            return reply.get("payload")
                        error = reply.get("error")
                        code = reply.get("errorCode") or (error.get("code") if isinstance(error, dict) else None)
                        if code is None and isinstance(error, dict):
                            code = error.get("errorCode")
                        raise RPCError(f"{method}: {code or 'refused'} {error or ''}")
                    raise ConnectionError(f"Host {self.number} closed {method}")
                request(1, "hello", {
                    "protocolVersion": control["protocolVersion"],
                    "token": control["token"],
                    "clientKind": "app",
                })
                return request(2, kind, payload or {})


class Stack:
    def __init__(self, args, log):
        self.run = Path(tempfile.mkdtemp(prefix="peer-smoke-", dir=args.runs)).resolve()
        self.node = shutil.which("node")
        require(self.node, "node was not found on PATH")
        self.log = log
        self.ids = {}
        self.ready = False
        command = [self.node, str(STACK), "start", str(args.cloud), str(args.host), str(self.run),
                   str(args.port), "--hosts", "3" if args.legacy_host else "2",
                   "--web-root", str(args.web_root)]
        if args.legacy_host:
            command += ["--host-exe", f"3={args.legacy_host}"]
        self.proc = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                     text=True, encoding="utf-8", errors="replace",
                                     creationflags=subprocess.CREATE_NO_WINDOW)
        self.reader = Thread(target=self.read_output)
        self.reader.start()

    def read_output(self):
        for line in self.proc.stdout:
            if line.startswith("Password:"):
                continue
            self.log("stack " + line.rstrip())
            if match := re.match(r"HOST READY Host (\d+) (\S+) ", line):
                self.ids[int(match[1])] = match[2]
            if line.startswith("READY "):
                self.ready = True

    def command(self, action, *args):
        subprocess.run([self.node, str(STACK), action, str(self.run), *map(str, args)],
                       check=True, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW)

    def check_ready(self):
        require(self.proc.poll() is None, "stack exited during startup")
        return self.ready

    def restart(self, host):
        previous = host.control()["pid"]
        self.command("restart-host", host.number)

        def came_back():
            require(self.proc.poll() is None, "stack exited during restart")
            try:
                if host.control()["pid"] != previous:
                    return host.call("privateCloud.status")["relayStatus"]["state"] == "connected"
            except (OSError, RPCError, ValueError):
                return False
            return False

        wait(f"Host {host.number} did not reconnect", came_back, seconds=50)

    def stop(self):
        if self.proc.poll() is None:
            self.command("stop")
        exit_code = self.proc.wait(timeout=85)
        self.reader.join(timeout=5)
        require(exit_code == 0, f"stack exited with {exit_code}")
        require(not any(self.run.iterdir()), f"stack left data in {self.run}")
        self.run.rmdir()
        self.log("PASS cleanup")


def install_fake(host):
    fixture = host.home / "worker"
    fixture.mkdir()
    # Keep the real CLI out of the fixture. The node script name is what the
    # first-message guard expects for a Codex process in the isolated terminal.
    launcher = fixture / "codex"
    launcher.write_text(
        # The prompt a local task is started with comes as an argument.
        "require('fs').writeFileSync(__dirname + '/argv.json', JSON.stringify(process.argv.slice(2)));\n"
        "require('child_process').execFileSync("
        f"{json.dumps(sys.executable)}, [{json.dumps(str(Path(__file__).resolve()))}, "
        f"'fake-worker', {json.dumps(str(fixture))}], {{stdio:'inherit'}});\n",
        encoding="ascii",
    )
    node = shutil.which("node")
    require(node, "node was not found on PATH")
    script = fixture / "codex.cmd"
    script.write_text(f'@echo off\n"{node}" "%~dp0codex" %*\n', encoding="utf-8")
    # Reports come from Hooks, which a new runtime has off. The Host is
    # isolated, so nothing of the user's Codex is written.
    host.call("runtimeSettings.update", {"agentStatusHooks": {"codex": True}})
    host.call("agentProfile.upsert", {
        "agentType": "codex", "name": "Peer smoke fake", "command": str(script),
    })
    status = host.call("peerAccess.status")
    profile = next(p for p in status["profiles"] if p["name"] == "Peer smoke fake")
    project, = host.call("project.list")
    workspace, = host.call("workspace.listAll")
    settings = status["settings"] | {
        "enabled": True, "projectIds": [project["id"]],
        "profiles": {profile["id"]: profile["risks"]}, "maxConcurrent": 5,
    }
    result = host.call("peerAccess.update", {"expected": status["settings"], "settings": settings})
    require(result["open"], "recipient did not open its access scope")
    return {
        "projectId": project["id"], "workspaceId": workspace["id"], "profileId": profile["id"],
    }


def fake_worker(folder):
    """An inert UTF-8 ConPTY reader based on the Host first-message fixture."""
    system = ctypes.WinDLL("kernel32", use_last_error=True)
    system.GetStdHandle.restype = wintypes.HANDLE
    system.GetConsoleMode.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
    system.SetConsoleMode.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    system.ReadFile.argtypes = [wintypes.HANDLE, wintypes.LPVOID, wintypes.DWORD,
                                ctypes.POINTER(wintypes.DWORD), wintypes.LPVOID]
    handle = system.GetStdHandle(-10)
    mode = wintypes.DWORD()
    require(system.GetConsoleMode(handle, ctypes.byref(mode)), "fixture has no console")
    require(system.SetConsoleCP(65001), "could not set UTF-8 input")
    require(system.SetConsoleMode(handle, (mode.value | 0x200) & ~7), "could not set raw input")
    system.SetConsoleOutputCP(65001)
    sys.stdout.reconfigure(encoding="utf-8")
    idle = "\x1b[2J\x1b[H\x1b[?25h\u203a Ask Codex to do anything\n? for shortcuts\x1b[1;3H"
    print(idle, end="", flush=True)
    data = b""
    shown = False
    while True:
        buf, count = ctypes.create_string_buffer(512), wintypes.DWORD()
        if not system.ReadFile(handle, buf, 512, ctypes.byref(count), None) or not count.value:
            return
        data = (data + buf.raw[:count.value])[-16384:]
        # A real Agent draws what was pasted. The Host presses Enter only after
        # it saw output that followed the paste.
        if b"\x1b[201~" in data and not shown:
            shown = True
            print("\x1b[1;3H[Pasted text]", end="", flush=True)
        if b"\x1b[201~" in data and data.endswith((b"\r", b"\n")):
            if match := re.search(rb"PEER-SMOKE-[0-9a-f]{32}", data):
                marker = match[0].decode()
                with (folder / marker).open("ab") as receipt:
                    receipt.write(b"received\n")
                # What arrived, and what the command line carried.
                (folder / f"{marker}.input").write_bytes(data)
                print(f"\r\nFAKE received {marker}", flush=True)
                # A real Agent shows its empty composer again, or nothing more
                # can be typed into it.
                time.sleep(0.5)
                print(idle, end="", flush=True)
            data, shown = b"", False


def pair(source, recipient, recipient_id, source_id):
    shown = source.call("peerHosts.connect", {"runtimeId": recipient_id})
    question = recipient.call("peerAccess.status")["question"]
    require(question and question["runtimeId"] == source_id and question["code"] == shown["code"],
            "pairing codes or source do not match")
    for host, method, item in [(source, "peerHosts.confirm", shown), (recipient, "peerAccess.answer", question)]:
        host.call(method, {"requestId": item["requestId"], "code": item["code"], "agreed": True})
    def allowed():
        status = source.call("peerHosts.refresh", {"runtimeId": recipient_id})
        return status if status["state"] == "allowed" else None
    return wait("pairing did not become allowed", allowed)


def start_work(source, target, scope, attachment=None):
    message_id = str(uuid4())
    marker = "PEER-SMOKE-" + uuid4().hex
    body = {"messageId": message_id, "runtimeId": target, **scope, "text": marker}
    if attachment:
        body["attachments"] = [{"path": str(attachment)}]
    source.call("managementAgent.startRemoteRoomWorker", body)
    return message_id, marker


def room(host, project=None):
    return host.call("managementAgent.roomMessages", {"projectId": project} if project else {})


def containing(items, key, value):
    return next((item for item in items if item.get(key) == value), None)


def worker_seen(host, marker):
    receipt = host.home / "worker" / marker
    if receipt.is_file():
        require(receipt.read_bytes() == b"received\n", "task was submitted more than once")
        return True
    return False


def hook(host, work, event, payload):
    endpoint = (host.runtime / "agent-hooks" / "endpoint.cmd").read_text(encoding="utf-8")
    values = dict(re.findall(r"set (\w+)=(\S+)", endpoint))
    # Only an Agent whose conversation the Host can verify takes a further
    # message. For Codex that takes the transcript it names.
    native = str(uuid5(NAMESPACE_URL, work["sessionId"]))
    sessions = host.home / "worker" / "sessions" / "2027" / "01" / "01"
    sessions.mkdir(parents=True, exist_ok=True)
    transcript = sessions / f"rollout-2027-01-01T00-00-00-{native}.jsonl"
    cwd = str(host.home / "sample-project")
    if not transcript.exists():
        meta = {"id": native, "session_id": native, "cwd": cwd}
        transcript.write_text(json.dumps({"type": "session_meta", "payload": meta}) + "\n",
                              encoding="utf-8")
    body = json.dumps({
        "terminalSessionId": work["sessionId"], "workspaceId": work["workspaceId"],
        "tabId": work["tabId"], "hookEventName": event, "version": "1",
        "payload": {"session_id": native, "transcript_path": str(transcript), "cwd": cwd, **payload},
    }).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{values['ALERA_AGENT_HOOK_PORT']}/hook/codex", body, {
            "Content-Type": "application/json",
            "X-Alera-Agent-Hook-Token": values["ALERA_AGENT_HOOK_TOKEN"],
        })
    with urllib.request.urlopen(request, timeout=10) as reply:
        require(reply.status in (200, 204), f"Host did not take the {event} Hook")


def report(source, recipient, project, message_id, marker):
    def running():
        page = room(recipient)
        if not worker_seen(recipient, marker):
            return None
        # A task that was sent again has its earlier, ended message too.
        for item in (it for it in page["messages"] if it.get("text") == marker):
            # A task names its work as the one it is addressed to.
            work_id = item.get("assignmentId") or (item.get("target") or {}).get("id")
            assignment = containing(page["assignments"], "id", work_id)
            if assignment and assignment["state"] == "running":
                return assignment
        return None

    work = wait("fake worker never received Enter", running, seconds=45)
    text = f"Report for {marker}"
    # The fake Agent reports the way a real one does, through its Host's Hook
    # receiver. Only a Hook ends the turn of a worker.
    hook(recipient, work, "UserPromptSubmit", {"prompt": marker})
    hook(recipient, work, "Stop", {"last_assistant_message": text})

    def arrived():
        page = room(source, project)
        return containing(page["assignments"], "id", message_id) and sum(
            msg.get("event") == "reported" and msg.get("text") == text for msg in page["messages"]
        ) == 1

    wait("report did not reach the sending Host exactly once", arrived, seconds=70)


def partials(host):
    return set((host.runtime / "peer-files").rglob(".*.part"))


def partial(host, before):
    for path in partials(host) - before:
        try:
            if 0 < path.stat().st_size < SIZE * 3 // 4:
                return path
        except FileNotFoundError:
            continue
    return None


@contextmanager
def pause_owned_host(host):
    # Control files for these PIDs are created under the supervisor-owned
    # run directory. Keep the handle until resume so PID reuse cannot retarget it.
    system = ctypes.WinDLL("kernel32", use_last_error=True)
    system.OpenProcess.restype = wintypes.HANDLE
    system.CloseHandle.argtypes = [wintypes.HANDLE]
    ntdll = ctypes.WinDLL("ntdll")
    ntdll.NtSuspendProcess.argtypes = ntdll.NtResumeProcess.argtypes = [wintypes.HANDLE]
    handle = system.OpenProcess(0x0800, False, host.control()["pid"])
    require(handle, "could not open the fixture Host for a controlled interruption")
    try:
        require(ntdll.NtSuspendProcess(handle) == 0, "could not suspend fixture Host")
        try:
            yield
        finally:
            require(ntdll.NtResumeProcess(handle) == 0, "could not resume fixture Host")
    finally:
        system.CloseHandle(handle)


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").digest()


def attachment_resume(stack, a, b, b_id, scope, file, project):
    before = partials(b)
    message, marker = start_work(a, b_id, scope, file)
    path = wait("did not observe a partial 20 MiB attachment", lambda: partial(b, before),
                seconds=35, interval=0.005)
    with pause_owned_host(a):
        wait("partial file vanished before restart", lambda: path.exists())
        prefix = path.stat()
        require(0 < prefix.st_size < SIZE, "transfer finished before the interruption")
        require(not worker_seen(b, marker), "worker started before its attachment arrived")
        stack.restart(b)
        kept = path.stat()
        require(kept.st_ino == prefix.st_ino and kept.st_size >= prefix.st_size,
                "recipient lost its partial file on restart")
    def resumed():
        try:
            require(path.stat().st_size >= kept.st_size, "transfer restarted from an earlier offset")
        except FileNotFoundError:
            pass
        return next(iter(path.parent.glob("*" + file.name)), None)

    received = wait("attachment did not complete after restart", resumed, seconds=95, interval=0.01)
    require(received.stat().st_ino == kept.st_ino, "transfer replaced the partial file")
    require(digest(received) == digest(file), "resumed attachment SHA-256 differs")
    wait("worker did not start after the resumed attachment", lambda: worker_seen(b, marker), seconds=45)
    # A worktree takes one worker at a time, so this work has to end.
    report(a, b, project, message, marker)


def revoked_transfer(a, b, a_id, b_id, scope, file, project):
    before = partials(b)
    message, marker = start_work(a, b_id, scope, file)
    path = wait("did not catch the second file in flight", lambda: partial(b, before),
                seconds=35, interval=0.005)
    with pause_owned_host(a):
        require(0 < path.stat().st_size < SIZE, "second transfer completed before revocation")
        b.call("peerAccess.revoke", {"runtimeId": a_id, "activeWork": "keep"})
        wait("revocation left a partial file", lambda: not path.exists())
    try:
        a.call("peerHosts.connect", {"runtimeId": b_id})
    except RPCError as error:
        require("revoked" in str(error).lower(), "connection failed for a reason other than revocation")
    else:
        raise RuntimeError("connection was allowed after revocation")

    def denied():
        item = containing(room(a, project)["messages"], "id", message)
        return item and item.get("delivery") in ("failed", "cancelled")

    wait("sender did not mark the revoked transfer failed or cancelled", denied, seconds=70)
    require(not worker_seen(b, marker) and not path.exists(), "revoked transfer started a worker or left a partial file")
    return message, marker


def run_steps(stack, args, log):
    wait("private stack did not start", stack.check_ready, seconds=155)
    a, b = Host(stack.run, 1), Host(stack.run, 2)
    a_id, b_id = stack.ids[1], stack.ids[2]
    discovery = [h.call("peerHosts.list") for h in (a, b)]
    if any(item.get("server") == "serverOutdated" for item in discovery):
        log("SKIP 伺服器太舊：需要支援 /v1/runtime/peers 的私有 cloud。配對及後續步驟未執行。")
        return
    install_fake(a)
    scope = install_fake(b)

    def sees(host, target):
        return containing(host.call("peerHosts.list")["hosts"], "runtimeId", target)

    wait("Hosts cannot see each other online", lambda: all(
        (sees(h, other) or {}).get("online") is True for h, other in [(a, b_id), (b, a_id)]
    ))
    log("PASS discovery")
    pair(a, b, b_id, a_id)
    log("PASS pair and scope")
    message, marker = start_work(a, b_id, scope)
    wait("task did not reach the fake terminal", lambda: worker_seen(b, marker), seconds=45)
    log("PASS dispatch to the real PTY")
    project = f"peer:{b_id}:{scope['projectId']}"
    report(a, b, project, message, marker)
    log("PASS report relayed to A")
    file = a.home / "sample-project" / "attachment-20m.txt"
    row = b"Disposable peer smoke attachment.\n"
    file.write_bytes((row * (1 + SIZE // len(row)))[:SIZE])
    attachment_resume(stack, a, b, b_id, scope, file, project)
    log("PASS 20 MiB attachment resumed across recipient restart")
    refused, refused_marker = revoked_transfer(a, b, a_id, b_id, scope, file, project)
    log("PASS revocation during transfer")
    b.call("peerAccess.forgetSource", {"runtimeId": a_id, "activeWork": "keep"})
    a.call("peerHosts.forget", {"runtimeId": b_id})
    pair(a, b, b_id, a_id)
    # Approved again, the user sends the same message once more.
    a.call("managementAgent.retryRoomMessage", {"messageId": refused})
    wait("resent task did not start its worker", lambda: worker_seen(b, refused_marker), seconds=95)
    report(a, b, project, refused, refused_marker)
    log("PASS the refused task was sent again and reported")
    existing, existing_marker = start_work(a, b_id, scope)
    wait("worker was not running before restart", lambda: worker_seen(b, existing_marker), seconds=45)
    stack.restart(a)
    report(a, b, project, existing, existing_marker)
    require(worker_seen(b, existing_marker), "sender restart duplicated the assignment")
    log("PASS sender restart followed the same assignment and received its new report")

    if not args.legacy_host:
        log("SKIP mixed versions: pass --legacy-host with a pairing-capable Host without peerFilesV1")
        return
    old = Host(stack.run, 3)
    old_scope = install_fake(old)
    old_id = stack.ids[3]
    pair(a, old, old_id, a_id)
    a.call("managementAgent.remoteProjects", {"refresh": True})
    entry = wait("legacy Host capability was not listed", lambda:
                 containing(a.call("managementAgent.remoteProjects")["hosts"], "runtimeId", old_id))
    old_project = f"peer:{old_id}:{old_scope['projectId']}"
    if entry.get("supportsAttachments") is not False:
        # An older release that already takes files has to take both.
        small = a.home / "sample-project" / "attachment-small.txt"
        small.write_bytes(row * 64)
        for extra in (small, None):
            message, marker = start_work(a, old_id, old_scope, extra)
            report(a, old, old_project, message, marker)
        log("PASS mixed versions: the older Host took a task with a file and one without")
        return
    try:
        old_message, old_marker = start_work(a, old_id, old_scope, file)
    except RPCError as error:
        require(re.search(r"attachments_not_supported|newer Alera|update Alera", str(error), re.I),
                "legacy refusal did not explain missing attachment support")
    else:
        def update_hint():
            msg = containing(room(a)["messages"], "id", old_message)
            return msg and re.search(r"attachment|file", str(msg.get("problem")), re.I) and re.search(
                r"update|newer|does not support", str(msg.get("problem")), re.I)
        wait("legacy refusal did not explain missing attachment support", update_hint, seconds=60)
        require(not worker_seen(old, old_marker), "legacy Host ran the task without the attachment")
    _, marker = start_work(a, old_id, old_scope)
    wait("legacy Host refused task without attachments", lambda: worker_seen(old, marker), seconds=45)
    log("PASS mixed versions: clear refusal with a file, successful task without one")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cloud", required=True, type=Path)
    parser.add_argument("--host", required=True, type=Path)
    parser.add_argument("--legacy-host", type=Path)
    parser.add_argument("--web-root", required=True, type=Path)
    parser.add_argument("--runs", required=True, type=Path)
    parser.add_argument("--port", type=int, default=18480)
    args = parser.parse_args()
    require(sys.platform == "win32", "This smoke uses a Windows ConPTY fixture")
    args.runs.mkdir(parents=True, exist_ok=True)
    log_path = args.runs / f"peer-smoke-{uuid4().hex}.log"
    print(f"Log: {log_path}", flush=True)
    with log_path.open("x", encoding="utf-8", buffering=1) as output:
        def log(line):
            print(line, flush=True)
            print(line, file=output)
        stack = Stack(args, log)
        success = True
        try:
            run_steps(stack, args, log)
        except (Exception, KeyboardInterrupt) as error:
            log(f"FAIL {error}")
            success = False
        finally:
            try:
                stack.stop()
            except Exception as error:
                log(f"FAIL cleanup: {error}")
                success = False
    return 0 if success else 1


if __name__ == "__main__":
    if sys.argv[1:2] == ["fake-worker"]:
        fake_worker(Path(sys.argv[2]))
    else:
        sys.stdout.reconfigure(encoding="utf-8")
        raise SystemExit(main())
