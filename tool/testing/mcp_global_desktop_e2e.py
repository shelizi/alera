"""Live Windows Host + real GPUI windows, optionally an isolated Classic build.

No provider CLI, fake App ACK, production profile, or keyboard automation.
All MCP calls execute inside the disposable Host's own Agent PTY. The outer
process launches only explicitly selected candidates and owns their cleanup.
"""
from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from mcp_ui_agent_desktop_e2e import HostRpc, call_mcp

ROOT = Path(__file__).resolve().parents[2]
BUILD = ROOT / "build" / "windows"
AGENT = "mcp-global-fixture-agent"
AGENT_TAB = "mcp-global-fixture-terminal"
WA, WB = "mcp-global-workspace-a", "mcp-global-workspace-b"
PA, PB = "mcp-global-project-a", "mcp-global-project-b"
MARK_A, MARK_B = "MCP_GLOBAL_EDITOR_ALPHA_7249", "MCP_GLOBAL_EDITOR_BETA_5831"
GRAPH_MARK = "MCP_GLOBAL_COMMIT_BODY_9217"
DIFF_MARK = "MCP_GLOBAL_BRANCH_PATCH_4286"
TERMINAL_MARK = "MCP_GLOBAL_PTY_OUTPUT_0194"
CLASSIC_MARK = "MCP_GLOBAL_CLASSIC_DISK_5173"
CLASSIC_TAB = "mcp-global-classic-unmounted"
CLASSIC_DRAFT = "mcp-global-classic-draft"
CLASSIC_MARKDOWN = "mcp-global-classic-markdown"
CLASSIC_PDF = "mcp-global-classic-pdf"
CLASSIC_HISTORY = "mcp-global-classic-history"
CLASSIC_DIFF = "mcp-global-classic-diff"
DRAFT_MARK = "MCP_GLOBAL_DRAFT_6672"
MARKDOWN_MARK = "MCP_GLOBAL_MARKDOWN_1048"
PDF_MARK = "MCP_GLOBAL_PDF_LAST_PAGE_9253"
CLASSIC_GRAPH_MARK = "MCP_GLOBAL_CLASSIC_OLDEST_COMMIT_8472"
CLASSIC_DIFF_MARK = "MCP_GLOBAL_CLASSIC_LATE_PATCH_2243"


def require(condition, label):
    if not condition:
        raise AssertionError(label)


def write_report(path, value):
    pending = path.with_suffix(".tmp")
    pending.write_text(json.dumps(value, indent=2), encoding="utf-8")
    pending.replace(path)


def checked_root(root: Path) -> Path:
    root = root.resolve()
    require(root.parent == BUILD.resolve() and root.name.startswith("mcp-global-e2e-"),
            "fixture root must be a dedicated ignored Windows build child")
    return root


def invoke(cli: Path, runtime: Path, *args, timeout=35, env=None):
    # Put the runtime selector on every command, even read-only status calls.
    completed = subprocess.run([str(cli), args[0], "--runtime-dir", str(runtime),
                                "--json", *args[1:]], capture_output=True, text=True,
                               encoding="utf-8", errors="replace", timeout=timeout, env=env)
    require(completed.returncode == 0, "isolated CLI failed: " + args[0] + "/" + args[1])
    return json.loads(completed.stdout)


def wait_for(predicate, label, timeout=45):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(.35)
    raise AssertionError(label)


def visible(pid):
    count = 0
    user32 = ctypes.windll.user32
    callback_type = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)

    def inspect(hwnd, _):
        nonlocal count
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            count += 1
        return True

    user32.EnumWindows(callback_type(inspect), 0)
    return count > 0


def git(path, *args, env):
    completed = subprocess.run(["git", "-C", str(path), "-c", "user.name=MCP fixture",
        "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
        "-c", "core.hooksPath=" + str(path.parent / "empty-hooks"), *args],
        env=env, capture_output=True, encoding="utf-8", text=True, timeout=30)
    require(completed.returncode == 0, "fixture Git command failed: " + args[0])
    return completed.stdout.strip()


def pdf_fixture(path, marker, pages=18):
    # Minimal text PDF with precise byte offsets. No PDF viewer or OCR is
    # mocked: the application must extract this text with its real backend.
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>", None,
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    page_ids = []
    for index in range(pages):
        page_id = len(objects) + 1
        page_ids.append(f"{page_id} 0 R")
        text = marker if index == pages - 1 else f"Fixture page {index + 1}"
        stream = f"BT /F1 12 Tf 60 700 Td ({text}) Tj ET\n".encode("ascii")
        objects.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {page_id + 1} 0 R >>".encode("ascii"))
        objects.append(f"<< /Length {len(stream)} >>\nstream\n".encode("ascii") + stream + b"endstream")
    objects[1] = f"<< /Type /Pages /Count {pages} /Kids [{' '.join(page_ids)}] >>".encode("ascii")
    data = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = [0]
    for index, obj in enumerate(objects, 1):
        offsets.append(len(data))
        data += f"{index} 0 obj\n".encode("ascii") + obj + b"\nendobj\n"
    xref = len(data)
    data += f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode("ascii")
    for offset in offsets[1:]:
        data += f"{offset:010} 00000 n \n".encode("ascii")
    data += f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode("ascii")
    path.write_bytes(data)


def setup_repo(path, marker, env, large=False):
    path.mkdir()
    git(path, "init", "-b", "main", env=env)
    (path / "fixture.txt").write_text("first line\n" + marker + "\n", encoding="utf-8")
    (path / "classic.txt").write_text(CLASSIC_MARK + "\n", encoding="utf-8")
    files = ["fixture.txt", "classic.txt"]
    if large:
        (path / "preview.md").write_text("# Fixture\n" + MARKDOWN_MARK, encoding="utf-8")
        pdf_fixture(path / "preview.pdf", PDF_MARK)
        files.extend(["preview.md", "preview.pdf"])
        for index in range(27):
            name = f"file{index:02}.txt"
            (path / name).write_text("original\n", encoding="utf-8")
            files.append(name)
    git(path, "add", "--", *files, env=env)
    git(path, "commit", "-m", "fixture base", "-m", CLASSIC_GRAPH_MARK if large else GRAPH_MARK, env=env)
    if large:
        for index in range(33):
            (path / "history.txt").write_text(f"commit {index}\n", encoding="utf-8")
            git(path, "add", "--", "history.txt", env=env)
            git(path, "commit", "-m", f"fixture history {index}", env=env)
    base = git(path, "rev-parse", "HEAD", env=env)
    git(path, "checkout", "-b", "topic", env=env)
    if large:
        patches = []
        for index in range(27):
            name = f"file{index:02}.txt"
            (path / name).write_text((CLASSIC_DIFF_MARK if index == 22 else "changed") + "\n", encoding="utf-8")
            patches.append(name)
        git(path, "add", "--", *patches, env=env)
    else:
        (path / "patch.txt").write_text(DIFF_MARK + "\n", encoding="utf-8")
        git(path, "add", "--", "patch.txt", env=env)
    git(path, "commit", "-m", "fixture comparison", env=env)
    topic = git(path, "rev-parse", "HEAD", env=env)
    git(path, "checkout", "main", env=env)
    require(Path(git(path, "rev-parse", "--show-toplevel", env=env)).resolve() == path.resolve(),
            "Git fixture escaped dedicated repository")
    require(git(path, "worktree", "list", "--porcelain", env=env).count("worktree ") == 1,
            "unexpected worktree in fixture")
    require(git(path, "rev-parse", "HEAD", env=env) == base, "base branch changed")
    return base, topic


def tab_record(tab_id, workspace, kind, title, payload):
    now = datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
    return dict(id=tab_id, workspaceId=workspace, kind=kind, title=title,
                createdAt=now, updatedAt=now, payload=payload)


def inner(opts):
    root = checked_root(opts.root)
    runtime = root / "e2e_support" / "terminal_host"
    require(os.environ.get("ALERA_TERMINAL_HANDLE") == AGENT
            and os.environ.get("ALERA_WORKSPACE_ID") == WA
            and len(os.environ.get("ALERA_MCP_UI_TOKEN", "")) == 64,
            "not the exact disposable Host-owned Agent PTY")
    pids = json.loads((root / "windows.json").read_text(encoding="utf-8"))
    checks = []
    phase = "registry"
    report = root / "inner-report.json"

    def passed(name):
        checks.append(name)
        print("MCP_GLOBAL_DESKTOP_PASS " + name, flush=True)

    def mcp(name, args, ok=True):
        result = call_mcp(opts.cli, runtime, "alera." + name, args)
        require((result.get("isError") is False) == ok, "MCP outcome mismatch: " + name)
        return result.get("structuredContent") or {}

    def windows():
        rpc = HostRpc(runtime)
        try:
            result = rpc.request("uiControl.windows", {"sessionId": AGENT, "workspaceId": WA,
                "capability": os.environ["ALERA_MCP_UI_TOKEN"]})
            ids = result.get("windows", [])
            matches = [[w for w in ids if w.startswith(f"native-{pid}-")] for pid in pids["native"]]
            classic = [w for w in ids if not w.startswith("native-")]
            if all(len(m) == 1 for m in matches) and len(classic) == int(pids["classic"] is not None):
                return matches[0][0], matches[1][0], classic[0] if classic else None
            return None
        finally:
            rpc.close()

    def inventory():
        result = mcp("list_tabs", {})
        require(not result.get("nextAfterTabId"), "fixture exceeded bounded inventory")
        require(all("payload" not in t for t in result["items"]), "private tab payload exposed")
        return result["items"]

    def native_tab(window, workspace, kind):
        matches = [t for t in inventory() if t.get("windowId") == window
                   and t.get("workspaceId") == workspace and t.get("kind") == kind]
        return matches[-1] if matches else None

    def hit(query, workspace, source, expected_id, window=None):
        args = dict(query=query, workspaceId=workspace, source=source)
        if window is not None:
            args["windowId"] = window
        for _ in range(20):
            result = mcp("search_tabs", args)
            match = next((h for h in result["items"] if h["tab"]["tabId"] == expected_id), None)
            if match:
                require(query in match["snippet"], "incorrect content match")
                return match
            if not result.get("nextAfterTabId"):
                break
            args["afterTabId"] = result["nextAfterTabId"]
            for reply, key in [("nextSource", "resumeSource"), ("nextBeforeCursor", "beforeCursor"),
                               ("nextPdfCursor", "pdfCursor"), ("nextGitCursor", "gitCursor"),
                               ("nextGitDiffCursor", "gitDiffCursor")]:
                args.pop(key, None)
                if result.get(reply) is not None:
                    args[key] = result[reply]
        raise AssertionError("expected registered Tab was not found")

    def applied(name, **args):
        reply = mcp(name, args)
        require(reply.get("status") == "applied" and reply.get("windowId") == args["windowId"],
                "missing genuine App applied receipt: " + name)
        return reply

    try:
        if pids.get("hostOnly") is True:
            phase = "host_only_inventory"
            items = inventory()
            require(any(t["tabId"] == AGENT_TAB and t["workspaceId"] == WA for t in items)
                    and any(t["tabId"] == CLASSIC_TAB and t["workspaceId"] == WB and t["projectId"] == PB for t in items),
                    "real Host cross-project inventory incomplete")
            passed("real_host_cross_project_inventory")
            phase = "host_only_terminal"
            print(TERMINAL_MARK, flush=True)
            time.sleep(.8)
            hit(TERMINAL_MARK, WA, "terminal", AGENT_TAB)
            passed("real_host_owned_conpty_search")
            phase = "host_only_denials"
            mcp("read_tab", {"tabId": CLASSIC_TAB}, False)
            mcp("read_tab", {"tabId": "mcp-global-not-an-open-tab"}, False)
            mcp("read_tab", {"tabId": CLASSIC_TAB, "relativePath": "../fixture.txt"}, False)
            passed("real_host_without_app_never_fakes_editor_content")
            write_report(report, dict(passed=len(checks), checks=checks, ok=True, hostOnly=True))
            return
        one, two, classic = wait_for(windows, "two real native windows did not register", 60)
        passed("exact_pid_bound_windows")
        phase = "open_editors"
        applied("open_file", projectId=PA, workspaceId=WA, windowId=one,
                relativePath="fixture.txt", line=2, column=1)
        applied("open_file", projectId=PB, workspaceId=WB, windowId=two,
                relativePath="fixture.txt", line=2, column=1)
        a = wait_for(lambda: native_tab(one, WA, "editor"), "first live editor not discoverable")
        b = wait_for(lambda: native_tab(two, WB, "editor"), "second live editor not discoverable")
        require(a["projectId"] == PA and b["projectId"] == PB and a["tabId"] != b["tabId"],
                "cross-project native identities not distinct")
        passed("actual_cross_project_editor_open_and_inventory")
        phase = "read_and_search"
        for tab, marker, ws, win in [(a, MARK_A, WA, one), (b, MARK_B, WB, two)]:
            reply = mcp("read_tab", {"tabId": tab["tabId"]})
            require(reply["windowId"] == win and marker in reply["page"]["text"], "wrong editor content")
            require(reply["page"]["dirty"] is False, "unexpected dirty fixture")
            found = hit(marker, ws, "editor", tab["tabId"])
            require(found["windowId"] == win and found["line"] == 2 and found["column"] == 1,
                    "wrong editor search position")
        passed("actual_cross_window_editor_read_and_search")
        phase = "select_and_deny"
        applied("select_tab", projectId=PB, workspaceId=WB, windowId=two, tabId=b["tabId"])
        mcp("read_tab", {"tabId": b["tabId"], "windowId": one}, False)
        mcp("read_tab", {"tabId": "mcp-global-not-an-open-tab"}, False)
        mcp("read_tab", {"tabId": b["tabId"], "relativePath": "../fixture.txt"}, False)
        mcp("select_tab", {"tabId": b["tabId"], "workspaceId": WA, "projectId": PA, "windowId": one}, False)
        passed("actual_select_and_wrong_owner_denied")
        phase = "terminal"
        print(TERMINAL_MARK, flush=True)
        time.sleep(.8)
        found = hit(TERMINAL_MARK, WA, "terminal", AGENT_TAB)
        require(found["tab"]["tabId"] == AGENT_TAB, "PTY output not bound to actual Tab")
        passed("actual_conpty_terminal_search")
        phase = "graph"
        applied("open_git_graph", windowId=one, allBranches=True)
        graph = wait_for(lambda: native_tab(one, WA, "gitHistory"), "real graph not discoverable")
        found = hit(GRAPH_MARK, WA, "gitHistory", graph["tabId"])
        require(found["windowId"] == one, "graph match wrong window")
        passed("actual_git_graph_commit_body")
        phase = "branch_compare"
        applied("compare_branches", windowId=one, baseRef="main", headRef="topic")
        diff = wait_for(lambda: native_tab(one, WA, "gitDiff"), "real branch comparison not discoverable")
        # Comparison rendering may load its selected patch asynchronously.
        def diff_ready():
            result = call_mcp(opts.cli, runtime, "alera.read_tab", {"tabId": diff["tabId"]})
            return result.get("isError") is False and DIFF_MARK in (result.get("structuredContent") or {}).get("page", {}).get("text", "")
        wait_for(diff_ready, "real branch comparison patch not ready")
        hit(DIFF_MARK, WA, "gitDiff", diff["tabId"])
        passed("actual_git_branch_diff_read_and_search")
        if classic is not None:
            phase = "classic_unmounted"
            applied("focus_workspace", projectId=PA, workspaceId=WA, windowId=classic)
            reply = mcp("read_tab", {"tabId": CLASSIC_TAB, "windowId": classic})
            require(CLASSIC_MARK in reply["page"]["text"] and reply["coverage"] == "unmountedEditorSource",
                    "Classic did not read the registered unmounted source")
            hit(CLASSIC_MARK, WB, "editor", CLASSIC_TAB)
            passed("actual_classic_unmounted_editor_and_cross_edition_inventory")
            phase = "classic_draft_markdown"
            draft = mcp("read_tab", {"tabId": CLASSIC_DRAFT, "windowId": classic})
            require(draft["coverage"] == "recoveredUntitledDraft" and draft["page"]["dirty"] is True
                    and DRAFT_MARK in draft["page"]["text"], "Classic scratch recovery failed")
            hit(MARKDOWN_MARK, WB, "markdown", CLASSIC_MARKDOWN, classic)
            passed("actual_classic_unmounted_draft_and_markdown")
            phase = "classic_pdf"
            pdf = hit(PDF_MARK, WB, "pdf", CLASSIC_PDF, classic)
            require(pdf["pageNumber"] == 18, "Classic PDF continuation wrong page")
            passed("actual_classic_pdf_continuation")
            phase = "classic_git"
            history = hit(CLASSIC_GRAPH_MARK, WB, "gitHistory", CLASSIC_HISTORY, classic)
            require(history["commitNumber"] > 32, "Classic history did not continue past first batch")
            patch = hit(CLASSIC_DIFF_MARK, WB, "gitDiff", CLASSIC_DIFF, classic)
            require(patch["fileNumber"] == 23 and patch["filePath"] == "file22.txt",
                    "Classic Diff continuation wrong file")
            passed("actual_classic_git_history_and_diff_continuation")
        write_report(report, dict(passed=len(checks), checks=checks, ok=True))
    except Exception as error:
        write_report(report, dict(passed=len(checks), checks=checks, ok=False,
            phase=phase, failureType=type(error).__name__, reason=str(error)[:180]))
        raise


def outer(opts):
    root = checked_root(opts.root)
    require(os.name == "nt" and not root.exists(), "refusing to reuse existing fixture")
    cli = opts.cli.resolve()
    gpui = opts.gpui.resolve() if opts.gpui else None
    require(cli.is_file() and (opts.host_only or (gpui is not None and gpui.is_file())), "candidate executable missing")
    require(not opts.host_only or opts.classic is None, "Host-only preflight cannot start Classic")
    # For Classic the exact disposable support path must be embedded in the
    # Debug kernel, and the native runner must have its separate E2E App ID.
    classic = opts.classic.resolve() if opts.classic else None
    support = root / "e2e_support"
    if classic:
        require(classic.is_file(), "Classic E2E candidate missing")
        require("dev.leynier.alera.rope-save-e2e".encode("utf-16le") in classic.read_bytes(),
                "refusing production Classic single-instance executable")
        kernel = classic.parent / "data" / "flutter_assets" / "kernel_blob.bin"
        require(kernel.is_file(), "Classic must be a Debug E2E build")
        data = kernel.read_bytes()
        require(str(support).encode() in data or support.as_posix().encode() in data,
                "Classic E2E kernel does not embed this exact support root")
        del data
    root.mkdir(parents=True)
    runtime = support / "terminal_host"
    runtime.mkdir(parents=True)
    home = root / "home"
    home.mkdir()
    (root / "empty-hooks").mkdir()
    # Prevent inherited Git selectors, provider credentials and smoke flags
    # from redirecting the fixture. Never enumerate or log their values.
    env = {key: value for key, value in os.environ.items()
           if not key.upper().startswith(("GIT_", "ALERA_", "CODEX_", "CLAUDE_", "ANTHROPIC_", "OPENAI_", "GEMINI_"))
           and key.upper() not in {"GH_TOKEN", "GITHUB_TOKEN", "GOOGLE_API_KEY", "AZURE_OPENAI_API_KEY"}}
    env.update(HOME=str(home), USERPROFILE=str(home),
        APPDATA=str(home / "AppData" / "Roaming"), LOCALAPPDATA=str(home / "AppData" / "Local"),
        ALERA_RUNTIME_DIR=str(runtime), ALERA_CLI_PATH=str(cli),
        ALERA_TERMINAL_WORKER_PROCESS="0", ALERA_MCP_PROFILE_INJECTION="0",
        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    for key in ("APPDATA", "LOCALAPPDATA"):
        Path(env[key]).mkdir(parents=True)
    a, b = root / "project-a", root / "project-b"
    children = []
    logs = []
    result = dict(ok=False, phase="fixture", checks=[])
    host = None
    try:
        revisions = [setup_repo(a, MARK_A, env), setup_repo(b, MARK_B, env, large=classic is not None)]
        result["phase"] = "host"
        # Explicit foreground Host child: no production daemon or auto-start.
        control = runtime / "runtime-host.json"
        import secrets
        token = secrets.token_hex(32)
        host_log = (root / "host.log").open("wb")
        logs.append(host_log)
        host = subprocess.Popen([str(cli), "runtime-host", "--runtime-dir", str(runtime),
            "--control-file", str(control), "--token", token,
            "--empty-shutdown-delay-seconds", "120", "--detached-session-shutdown-delay-seconds", "120"],
            cwd=root, env=env, stdin=subprocess.DEVNULL, stdout=host_log, stderr=subprocess.STDOUT)
        def host_ready():
            require(host.poll() is None, "isolated Host exited before ready")
            try:
                return json.loads(control.read_text(encoding="utf-8")).get("pid") == host.pid
            except (OSError, ValueError):
                return False
        wait_for(host_ready, "isolated Host not ready")
        for path, pid, wid in [(a, PA, WA), (b, PB, WB)]:
            invoke(cli, runtime, "project", "add", "--id", pid, "--name", pid,
                "--repo-path", str(path), "--kind", "git-repository", env=env)
            invoke(cli, runtime, "workspace", "register", "--id", wid, "--project-id", pid,
                "--name", wid, "--path", str(path), "--kind", "main", env=env)
        rpc = HostRpc(runtime)
        try:
            rpc.request("tab.upsert", tab_record(AGENT_TAB, WA, "terminal", "Isolated MCP Agent",
                dict(terminalSessionId=AGENT, agentType="codex", spawnOnCreate=True)))
            if opts.host_only:
                rpc.request("tab.upsert", tab_record(CLASSIC_TAB, WB, "editor", "classic.txt", {"filePath": "classic.txt"}))
            if classic:
                for tab_id, kind, title, payload in [
                    (CLASSIC_TAB, "editor", "classic.txt", {"filePath": "classic.txt"}),
                    (CLASSIC_DRAFT, "editor", "Untitled 1", {"untitled": True}),
                    (CLASSIC_MARKDOWN, "markdownViewer", "preview.md", {"filePath": "preview.md"}),
                    (CLASSIC_PDF, "pdf", "preview.pdf", {"filePath": "preview.pdf"}),
                    (CLASSIC_HISTORY, "gitHistory", "Git History", {"gitHistoryAllBranches": True}),
                    (CLASSIC_DIFF, "gitDiff", "Branch Compare", {"gitDiffSource": "branchCompare",
                        "gitDiffCommitOid": revisions[1][1], "gitDiffParentOid": revisions[1][0], "gitDiffScope": "all"}),
                ]:
                    rpc.request("tab.upsert", tab_record(tab_id, WB, kind, title, payload))
                drafts = support / "untitled-drafts"
                drafts.mkdir()
                (drafts / (CLASSIC_DRAFT + ".txt")).write_text(DRAFT_MARK, encoding="utf-8")
        finally:
            rpc.close()
        wait_for(lambda: any(t.get("handle") == AGENT and t.get("running") is True
            for t in invoke(cli, runtime, "terminal", "list", "--workspace", WA, env=env).get("items", [])),
            "Host did not spawn actual Agent PTY")
        result["phase"] = "launch_windows"
        for i, path in enumerate([] if opts.host_only else [a, b]):
            log = (root / f"native-{i}.log").open("wb")
            logs.append(log)
            child = subprocess.Popen([str(gpui), str(path)], cwd=path,
                env=dict(env, ALERA_GPUI_STATE_DIR=str(root / f"native-state-{i}")),
                stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
            children.append(child)
            def ready():
                require(child.poll() is None, "GPUI exited before visible HWND")
                return visible(child.pid)
            wait_for(ready, "real GPUI window not visible", 75)
        native_pids = [child.pid for child in children]
        classic_pid = None
        if classic:
            log = (root / "classic.log").open("wb")
            logs.append(log)
            child = subprocess.Popen([str(classic)], cwd=classic.parent, env=env,
                stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
            children.append(child)
            wait_for(lambda: child.poll() is None and visible(child.pid), "Classic HWND unavailable", 75)
            classic_pid = child.pid
        write_report(root / "windows.json", dict(native=native_pids, classic=classic_pid, hostOnly=opts.host_only))
        result["phase"] = "agent_mcp"
        command = subprocess.list2cmdline(["python", str(Path(__file__).resolve()), "--inner",
            "--root", str(root), "--cli", str(cli)])
        invoke(cli, runtime, "terminal", "write", "--handle", AGENT, "--text", command, "--enter", env=env)
        report = root / "inner-report.json"
        wait_for(report.is_file, "live Agent MCP report timed out", 210)
        inner_result = json.loads(report.read_text(encoding="utf-8"))
        result.update(inner_result)
        require(inner_result["ok"], "inner Agent MCP acceptance failed")
        require(all(child.poll() is None for child in children), "test window exited during MCP")
        for path, (head, _) in zip([a, b], revisions):
            require(git(path, "rev-parse", "HEAD", env=env) == head
                and not git(path, "status", "--porcelain", env=env), "fixture repository mutated")
        result["checks"].append("real_fixture_git_unchanged")
        result["passed"] = len(result["checks"])
        result["ok"] = True
    except Exception as error:
        result["ok"] = False
        result.setdefault("failureType", type(error).__name__)
        result.setdefault("reason", str(error)[:180])
    finally:
        for child in reversed(children):
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=5)
        result["hostForcedTermination"] = False
        if host is not None and host.poll() is None:
            try:
                invoke(cli, runtime, "runtime", "stop", "--force", env=env)
                host.wait(timeout=15)
            except Exception:
                result["hostForcedTermination"] = True
                result["ok"] = False
                host.terminate()
                host.wait(timeout=10)
        result["ownedProcessesExited"] = all(c.poll() is not None for c in children) and (host is None or host.poll() is not None)
        for log in logs:
            log.close()
        # Never persist Host/Agent tokens in the result. The isolated runtime
        # remains for diagnosis; callers must not reuse it for another run.
        write_report(root / "result.json", result)
        print(json.dumps(result, ensure_ascii=True), flush=True)
    require(result["ok"] and result["ownedProcessesExited"], "live desktop acceptance failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--cli", required=True, type=Path)
    parser.add_argument("--gpui", type=Path)
    parser.add_argument("--classic", type=Path)
    parser.add_argument("--host-only", action="store_true", help="Actual Host/PTY preflight with no UI process")
    parser.add_argument("--inner", action="store_true")
    opts = parser.parse_args()
    if opts.inner:
        inner(opts)
    else:
        require(opts.host_only or opts.gpui is not None, "supply exact GPUI candidate or choose --host-only")
        outer(opts)
