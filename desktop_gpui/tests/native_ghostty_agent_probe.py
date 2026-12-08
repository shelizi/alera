"""Opt-in startup/exit acceptance for installed agent TUIs in an isolated PTY.

Only disposable user config, dummy local-provider credentials and an empty
workspace are used. No prompt, tool action, account login or model turn.
This is an interactive terminal-rendering smoke, not an API/model test.
"""
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time


def scrub_terminal(text):
    text = re.sub(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)", "", text)
    text = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", text)
    return text.replace("\x1b", "")


def build_agent_fixture(root, name, executable):
    root = root.resolve()
    if root.parent.parent.name.startswith("alera_gpui_stream_isolated_") is False:
        raise ValueError("Agent fixture must belong to disposable smoke workspace")
    executable = executable.resolve(strict=True)
    if name == "codex" and executable.name.lower() not in ("codex.exe", "codex.cmd"):
        raise ValueError("Expected installed Codex executable or cmd shim")
    if name == "claude" and executable.name.lower() != "claude.exe":
        raise ValueError("Expected installed Claude Code executable")
    if name not in ("codex", "claude"):
        raise ValueError("Unknown agent")
    root.mkdir()
    for child in ("home", "temp", "config"):
        (root / child).mkdir()
    home = root / "home"
    # Start from a small allowlist, not the inherited user environment.
    keep = ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT", "PATH",
            "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS", "ProgramFiles",
            "ProgramFiles(x86)", "ProgramW6432", "OS")
    env = {k: os.environ[k] for k in keep if k in os.environ}
    env.update({
        "HOME": str(home), "USERPROFILE": str(home),
        "APPDATA": str(home / "AppData/Roaming"),
        "LOCALAPPDATA": str(home / "AppData/Local"),
        "TEMP": str(root / "temp"), "TMP": str(root / "temp"),
        "XDG_CONFIG_HOME": str(root / "config"),
        "HTTP_PROXY": "http://127.0.0.1:9",
        "HTTPS_PROXY": "http://127.0.0.1:9",
        "ALL_PROXY": "http://127.0.0.1:9",
        "NO_PROXY": "127.0.0.1,localhost",
        "DISABLE_TELEMETRY": "1", "DISABLE_ERROR_REPORTING": "1",
        "DISABLE_AUTOUPDATER": "1",
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": str(root / "empty-git-config"),
        "GIT_TERMINAL_PROMPT": "0",
        "TERM": "xterm-256color", "COLORTERM": "truecolor",
    })
    if name == "codex":
        config = root / "config"
        env["CODEX_HOME"] = str(config)
        env["ALERA_GHOSTTY_FIXTURE_KEY"] = "dummy-local-fixture-key"
        (config / "config.toml").write_text(
            'model = "ghostty-fixture"\nmodel_provider = "fixture"\n'
            'approval_policy = "never"\nsandbox_mode = "read-only"\n'
            'check_for_update_on_startup = false\n'
            '[model_providers.fixture]\nname = "Local fixture"\n'
            'base_url = "http://127.0.0.1:9/v1"\nwire_api = "responses"\n'
            'env_key = "ALERA_GHOSTTY_FIXTURE_KEY"\nrequires_openai_auth = false\n',
            encoding="utf-8",
        )
        args = [str(executable), "--sandbox", "read-only", "--ask-for-approval", "never"]
        if executable.suffix.lower() == ".cmd":
            args = [env.get("ComSpec", "cmd.exe"), "/d", "/c", "call", *args]
    else:
        env.update({
            "CLAUDE_CONFIG_DIR": str(root / "config"),
            "ANTHROPIC_API_KEY": "dummy-local-fixture-key",
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:9",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
        })
        empty_mcp = root / "mcp.json"
        empty_mcp.write_text('{"mcpServers":{}}', encoding="utf-8")
        args = [str(executable), "--bare", "--strict-mcp-config",
                "--mcp-config", str(empty_mcp), "--tools", ""]
    return env, args


def launcher_main(name, executable, root):
    env, args = build_agent_fixture(root, name, executable)
    # The helper must survive a console Ctrl-C while the interactive
    # application processes that input. Do not ignore SIGINT in the child
    # or manufacture an exit receipt before the real child has exited.
    old_handler = signal.signal(signal.SIGINT, lambda *_: None)
    try:
        child = subprocess.Popen(args, cwd=root, env=env)
        returncode = child.wait()
        (root / "exited.txt").write_text(str(returncode), encoding="ascii")
        return returncode
    finally:
        signal.signal(signal.SIGINT, old_handler)


def exercise_agent(checked_cli, wait_ghostty_primary, executable, profile,
                   native_process, diagnostic_path, handle, workspace, name, agent_path):
    # Use the real agent CLI on the existing isolated ConPTY. Exit through
    # Ctrl+C, not an actual prompt or generated command.
    root = workspace / ("agent-" + name)
    if root.exists():
        raise RuntimeError("Agent fixture already exists")
    if any(c in str(agent_path) + str(root) + str(Path(__file__)) + sys.executable
           for c in ('"', '\r', '\n', '%', '&', '|', '^', '<', '>')):
        raise RuntimeError("Unsafe fixture path for Windows shell")
    def state(after=None):
        args = ["terminal", "--no-start", "read", "--handle", handle]
        if after is not None:
            args.extend(["--cursor", str(after), "--max-bytes", str(1024*1024)])
        s = checked_cli(executable, profile, *args, timeout=8)
        if native_process.poll() is not None or s.get("running") is not True:
            raise RuntimeError("Isolated GPUI or original PTY exited")
        return s
    def write(data, enter=False):
        args = ["terminal", "--no-start", "write", "--handle", handle, "--text", data]
        if enter:
            args.append("--enter")
        return checked_cli(executable, profile, *args, timeout=12)
    initial = int(state()["nextCursor"])
    command = ('"' + sys.executable + '" "' + str(Path(__file__).resolve()) +
               '" --launch ' + name + ' "' + str(agent_path.resolve()) +
               '" "' + str(root) + '"')
    write(command, enter=True)
    deadline = time.monotonic() + 25
    first = None
    patterns = {
        "codex": r"OpenAI\s+Codex|Welcome\s+to\s+Codex",
        "claude": r"Claude\s+Code|Welcome\s+to\s+Claude|Choose\s+the\s+text\s+style|Choose\s+a\s+theme|Select\s+a\s+theme|Quick\s+safety\s+check",
    }
    pattern = re.compile(patterns[name], re.I)
    last_clean = ""
    best_bytes = 0
    ansi_seen = False
    while time.monotonic() < deadline:
        out = state(initial)
        raw = str(out.get("text", ""))
        cursor = int(out["nextCursor"])
        best_bytes = max(best_bytes, cursor-initial)
        ansi_seen |= "\x1b[" in raw
        if (root / "exited.txt").is_file():
            raise RuntimeError(f"{name} exited before an interactive TUI was proven")
        last_clean = scrub_terminal(raw)
        match = pattern.search(last_clean)
        if match and ansi_seen and cursor-initial >= 400:
            first = cursor
            print(f"ISOLATED_GHOSTTY_AGENT_STARTUP name={name} marker={match.group(0)} bytes={cursor-initial}", flush=True)
            break
        time.sleep(0.25)
    if first is None:
        # Only show an opt-in bounded diagnostic from the disposable fixture,
        # with the fixture paths and dummy credential removed. Never dump
        # raw terminal bytes or the inherited user environment.
        if os.environ.get("ALERA_GHOSTTY_AGENT_FIXTURE_DIAG") == "1":
            safe = last_clean.replace(str(root), "<fixture>").replace(str(agent_path), "<agent>").replace("dummy-local-fixture-key", "<dummy>")
            safe = re.sub(r"[A-Za-z]:\\[^\r\n ]+", "<path>", safe)
            print("ISOLATED_AGENT_FIXTURE_DIAG " + repr(safe[-1200:]), flush=True)
        raise RuntimeError(f"{name} startup TUI not proven (new_bytes={best_bytes}, ansi={ansi_seen})")
    initial_frame = wait_ghostty_primary(native_process, diagnostic_path, cursor=first)
    # Exit without typing any prompt. A repeated Ctrl-C is safe in the
    # disposable cmd shell too. Never call taskkill on global agent names.
    for _ in range(3):
        if (root / "exited.txt").is_file():
            break
        # Claude's first-run menu requires two Ctrl-C events within its
        # confirmation window. One Host write avoids per-CLI launch latency.
        write("\x03\x03" if name == "claude" else "\x03")
        time.sleep(0.35)
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline and not (root / "exited.txt").is_file():
        state()
        time.sleep(0.2)
    if not (root / "exited.txt").is_file():
        if os.environ.get("ALERA_GHOSTTY_AGENT_FIXTURE_DIAG") == "1":
            raw = str(state(first).get("text", ""))
            safe = scrub_terminal(raw).replace(str(root), "<fixture>").replace("dummy-local-fixture-key", "<dummy>")
            safe = re.sub(r"[A-Za-z]:\\[^\r\n ]+", "<path>", safe)
            print("ISOLATED_AGENT_EXIT_DIAG " + repr(safe[-800:]), flush=True)
        raise RuntimeError(f"{name} did not return from isolated TUI after Ctrl-C")
    sentinel = workspace / ("agent-restored-" + name + ".txt")
    write('echo restored> "' + str(sentinel) + '"', enter=True)
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and not sentinel.is_file():
        state()
        time.sleep(0.2)
    if not sentinel.is_file() or sentinel.read_text(encoding="utf-8").strip() != "restored":
        raise RuntimeError(f"{name} TUI did not restore original shell")
    final = int(state()["nextCursor"])
    result = wait_ghostty_primary(native_process, diagnostic_path, cursor=final)
    print(f"ISOLATED_GHOSTTY_AGENT name={name} startup_bytes={first-initial} "
          f"startup_frames={initial_frame[3]} final_frames={result[3]} "
          f"original_shell_restored=1 model_turns=0", flush=True)
    return f"actual {name} startup TUI and original Shell restored on native Ghostty"


if __name__ == "__main__":
    if len(sys.argv) != 5 or sys.argv[1] != "--launch":
        raise SystemExit("Use only from the isolated Ghostty smoke harness")
    raise SystemExit(launcher_main(sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4])))
