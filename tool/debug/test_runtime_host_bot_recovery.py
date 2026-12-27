"""Windows integration test: Bots go on while the Runtime Host is replaced.

Usage:
  python tool/debug/test_runtime_host_bot_recovery.py [--live claude|codex] ALERA_EXE [REPLACEMENT_EXE]

Kills a private test Host in the middle of an answer, before a question is
answered and while a tool runs, and lets the next Host take over. The Agent
is a small program written by this test; no account is used. `--live` instead
sends three short messages to the real program with the account it is signed in
to. Build with
`--features alera-cli/isolated-host-conformance`: the test Host is started with
ALERA_TEST_ISOLATED_HOST=1, so it leaves the agent settings of the user alone.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_runtime_host_worker_recovery as recovery  # noqa: E402

ADAPTER = r"""
const fs = require('fs'), path = require('path'), {spawn} = require('child_process');
const seen = line => fs.appendFileSync(path.join(__dirname, 'seen.txt'), line + '\n');
const say = m => process.stdout.write(JSON.stringify({jsonrpc: '2.0', ...m}) + '\n');
const update = u => say({method: 'session/update', params: {sessionId: 's', update: u}});
const words = text => update({sessionUpdate: 'agent_message_chunk', content: {type: 'text', text}});
let asking = null, tools = null, calls = 0;
const waiting = new Map();
function connect(server) {
  const env = {...process.env};
  for (const {name, value} of server.env) env[name] = value;
  tools = spawn(server.command, server.args, {env, stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true});
  require('readline').createInterface({input: tools.stdout}).on('line', line => {
    const m = JSON.parse(line);
    waiting.get(m.id)?.(m);
  });
}
function call(method, params) {
  const id = ++calls;
  tools.stdin.write(JSON.stringify({jsonrpc: '2.0', id, method, params}) + '\n');
  return new Promise(done => waiting.set(id, done));
}
const end = id => say({id, result: {stopReason: 'end_turn'}});
require('readline').createInterface({input: process.stdin}).on('line', async line => {
  const m = JSON.parse(line);
  if (m.method === 'initialize') return say({id: m.id, result: {protocolVersion: 1, agentCapabilities: {loadSession: true}}});
  if (m.method === 'session/new' || m.method === 'session/load') {
    seen(m.method);
    if (m.params.mcpServers[0]) connect(m.params.mcpServers[0]);
    return say({id: m.id, result: {sessionId: 's'}});
  }
  if (m.method === 'session/prompt') {
    const text = m.params.prompt[0].text;
    seen(text);
    if (text.startsWith('count')) {
      let n = 0;
      const timer = setInterval(() => {
        words(++n + ' ');
        if (n === 60) { clearInterval(timer); end(m.id); }
      }, 80);
      return;
    }
    if (text === 'tools') {
      await call('initialize', {protocolVersion: '2025-06-18', capabilities: {}, clientInfo: {name: 'test', version: '1'}});
      for (let n = 0; n < 40; n++) {
        const answer = await call('tools/call', {name: 'alera.list_projects', arguments: {}});
        if (!answer.result || answer.result.isError) { words('failed ' + JSON.stringify(answer)); return end(m.id); }
        await new Promise(next => setTimeout(next, 100));
      }
      words('all tools answered');
      return end(m.id);
    }
    if (text === 'ask') {
      asking = m.id;
      const toolCall = {toolCallId: 'call', title: 'Run it', kind: 'execute', rawInput: {command: 'ls'}};
      update({sessionUpdate: 'tool_call', status: 'pending', ...toolCall});
      return say({id: 'question', method: 'session/request_permission', params: {sessionId: 's', toolCall,
        options: [{optionId: 'yes', name: 'Allow', kind: 'allow_once'}, {optionId: 'no', name: 'Reject', kind: 'reject_once'}]}});
    }
    words('done: ' + text);
    // A tool that goes on keeps the output of its Agent open.
    if (text === 'again') spawn(process.execPath, ['-e', 'setTimeout(() => {}, 40000)'], {stdio: 'inherit', windowsHide: true});
    return end(m.id);
  }
  if (m.id === 'question') {
    seen('answer ' + (m.result.outcome.optionId || m.result.outcome.outcome));
    return end(asking);
  }
  if (m.id !== undefined) say({id: m.id, error: {code: -32601, message: 'no'}});
}).on('close', () => process.exit());
"""


class Bot:
    def __init__(self, runtime, tools):
        self.runtime, self.tools, self.id = runtime, tools, str(uuid.uuid4())
        self.host = None

    def ask(self, method, **payload):
        if "generation" in payload:
            payload["managementSessionId"] = self.id
        return self.host.request(f"managementAgent.{method}", payload)

    def open(self, provider="claude"):
        """The conversation of a person: created and started by the app."""
        self.ask("createSession", managementSessionId=self.id, provider=provider, title="Test")
        self.ask("startSession", managementSessionId=self.id)
        return self.until(lambda live: live["phase"] == "ready", 60)

    def live(self):
        return self.ask("sessionStatus", managementSessionId=self.id)["live"]

    def until(self, done, seconds=20):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            live = self.live()
            assert live["phase"] != "failed", live
            if done(live):
                return live
            time.sleep(0.05)
        raise TimeoutError({key: live[key] for key in ("phase", "permissions", "actions", "error")})

    def prompt(self, text):
        self.ask("prompt", generation=self.live()["generation"], text=text)

    def record(self):
        return json.loads((self.runtime / "bot-workers" / f"{self.id}.json").read_text(encoding="utf-8"))

    def seen(self):
        return (self.tools / "seen.txt").read_text(encoding="utf-8").splitlines()

    def history(self):
        self.until(lambda live: live["historySavedThroughCursor"] == live["latestCursor"])
        items, page = [], {"hasMore": True, "nextSequence": 0}
        while page["hasMore"]:
            page = self.ask("sessionHistory", managementSessionId=self.id, limit=128,
                            afterSequence=page["nextSequence"])
            items += page["items"]
        cursors = [item["cursor"] for item in items]
        assert cursors == sorted(set(cursors)), cursors
        return [item["event"] for item in items]

    def said(self):
        updates = (event.get("update", {}) for event in self.history())
        return "".join(u["content"]["text"] for u in updates if u.get("sessionUpdate") == "agent_message_chunk")


def prepare(root):
    runtime, tools = root / "runtime", root / "tools"
    runtime.mkdir()
    tools.mkdir()
    (tools / "adapter.cjs").write_text(ADAPTER, encoding="utf-8")
    (tools / "claude-agent-acp.cmd").write_text('@node "%~dp0adapter.cjs"\r\n', encoding="utf-8")
    return Bot(runtime, tools)


def configure(bot, live):
    stored = bot.ask("preferences")
    preferences = stored["preferences"]
    if not live:
        preferences["adapterPaths"] = {"claude": str(bot.tools / "claude-agent-acp.cmd")}
    preferences["mcpEnabled"] = True
    preferences["mcpAutoApprove"] = False
    bot.ask("setPreferences", expectedRevision=stored["revision"], preferences=preferences)


def alive(pid):
    out = subprocess.run(["tasklist", "/FI", f"PID eq {pid}", "/NH"], capture_output=True, text=True).stdout
    return str(pid) in out


def check(bot, replace):
    print("in the middle of an answer, twice")
    bot.prompt("count")
    time.sleep(0.7)
    assert replace()["phase"] == "running"
    time.sleep(0.3)
    replace(1.5)
    bot.until(lambda live: live["phase"] == "ready")
    assert bot.said() == "".join(f"{n} " for n in range(1, 61)), bot.said()

    print("before a question is answered")
    bot.prompt("ask")
    asked = bot.until(lambda live: live["permissions"])
    live = replace()
    # One that was not kept yet comes again, with another key.
    assert [q["params"] for q in live["permissions"]] == [q["params"] for q in asked["permissions"]], live
    assert bot.seen()[-1] == "ask", "a question was answered by itself"
    bot.ask("permission", generation=live["generation"], turnId=live["turnId"],
            permissionKey=live["permissions"][0]["key"], optionId="no")
    bot.until(lambda live: live["phase"] == "ready")
    assert bot.seen()[-2:] == ["ask", "answer no"], bot.seen()

    print("while it uses the tools of Alera")
    bot.prompt("tools")
    time.sleep(1.2)
    replace(2)
    bot.until(lambda live: live["phase"] == "ready", 40)
    assert bot.said().endswith("all tools answered"), bot.said()

    print("while it has nothing to do, then stopped normally")
    replace()
    bot.prompt("again")
    bot.until(lambda live: live["phase"] == "ready")
    assert bot.seen() == ["session/new", "count", "ask", "answer no", "tools", "again"], bot.seen()
    assert sum(e["kind"] == "promptFinished" for e in bot.history()) == 4


def refuse_later(bot, replace):
    time.sleep(60)
    replace()
    time.sleep(60)
    live = bot.live()
    assert live["phase"] == "running" and len(live["permissions"]) == 1, live
    question = live["permissions"][0]
    refuse = next(o["optionId"] for o in question["params"]["options"] if o["kind"].startswith("reject"))
    bot.ask("permission", generation=live["generation"], turnId=live["turnId"],
            permissionKey=question["key"], optionId=refuse)
    live = bot.until(lambda live: live["phase"] == "ready" or live["permissions"], 90)
    if live["phase"] != "ready":
        bot.ask("cancel", generation=live["generation"], turnId=live["turnId"])
        bot.until(lambda live: live["phase"] == "ready", 60)
    assert not list(bot.runtime.rglob("hello.txt")), "a refused command ran"


def check_live(bot, replace):
    print("in the middle of an answer")
    bot.prompt("Write the numbers from 1 to 150, separated by spaces, and nothing else. Use no tools.")
    bot.until(lambda live: "3" in bot.said(), 90)
    print(f"  {len(bot.said().split())} numbers before")
    assert replace()["phase"] == "running"
    bot.until(lambda live: live["phase"] == "ready", 120)
    assert bot.said().split() == [str(n) for n in range(1, 151)], bot.said()

    print("a question that stays open for two minutes")
    models = next(o for o in bot.live()["configOptions"] if o["id"] == "model")["options"]
    older = next((m["value"] for m in models if m["value"].startswith("claude-haiku-4")), None)
    if older:
        # It cannot review its own commands, so it asks the person.
        bot.ask("setConfigOption", generation=bot.live()["generation"], configId="model", value=older)
        bot.until(lambda live: not live["configChangePending"], 30)
    bot.prompt("Run exactly this shell command once and nothing else: node -e \"require('fs').writeFileSync('hello.txt','hi')\"")
    live = bot.until(lambda live: live["permissions"] or live["phase"] == "ready", 90)
    if live["permissions"]:
        refuse_later(bot, replace)
    else:
        print("  the program did not ask, it reviewed the command by itself")

    print("the tools of Alera after the Host was replaced")
    bot.prompt("Call the Alera tool that lists projects once. Then answer only with TOOL-OK if it answered, else TOOL-FAILED.")
    deadline = time.monotonic() + 120
    while (live := bot.live())["phase"] != "ready" and time.monotonic() < deadline:
        for question in live["permissions"]:
            allow = next(o["optionId"] for o in question["params"]["options"] if o["kind"] == "allow_once")
            title = json.dumps(question["review"])
            assert "list_projects" in title, title
            bot.ask("permission", generation=live["generation"], turnId=live["turnId"],
                    permissionKey=question["key"], optionId=allow)
        time.sleep(0.5)
    assert "TOOL-OK" in bot.said(), bot.said()[-500:]


def main():
    live = None
    if sys.argv[1] == "--live":
        live = sys.argv[2]
        del sys.argv[1:3]
    old = Path(sys.argv[1]).resolve()
    new = Path(sys.argv[-1]).resolve()
    os.environ["ALERA_TEST_ISOLATED_HOST"] = "1"
    with tempfile.TemporaryDirectory(prefix="alera-bot-recovery-", ignore_cleanup_errors=True) as temporary:
        bot = prepare(Path(temporary).resolve())
        try:
            bot.host = recovery.Host(old, bot.runtime)
            configure(bot, live)
            first = bot.open(live or "claude")
            before = bot.record()

            def replace(pause=0.5):
                bot.host.kill()
                time.sleep(pause)
                started = time.monotonic()
                bot.host = recovery.Host(new, bot.runtime)
                live = bot.live()
                assert live["generation"] == first["generation"], live
                now = bot.record()
                assert all(now[key] == before[key] for key in ("workerPid", "programPid")), now
                print(f"  taken over {time.monotonic() - started:.1f}s after the next Host started")
                return live

            (check_live if live else check)(bot, replace)
            memory = subprocess.run(["tasklist", "/FI", f"PID eq {before['workerPid']}", "/NH", "/FO", "CSV"],
                                    capture_output=True, text=True).stdout.strip()
            print(f"  memory of the Worker: {memory}")
            bot.ask("stop", generation=first["generation"])
            deadline = time.monotonic() + 20
            while alive(before["workerPid"]) and time.monotonic() < deadline:
                time.sleep(0.2)
            assert not alive(before["workerPid"]), "a stopped Bot kept its Worker"
            print("PASS: every Host went on exactly where the last one ended")
        finally:
            if bot.host:
                bot.host.kill()
            subprocess.run([str(new), "__alera-stop-bot-workers", str(bot.runtime)], capture_output=True, timeout=60)


if __name__ == "__main__":
    main()
