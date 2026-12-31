# Alera Native Desktop (GPUI)

## Independent Alera desktop editions

**Alera Classic (Flutter)** remains the existing `Alera.exe` Windows desktop
application, AppUserModelID `dev.leynier.alera`, single-instance behavior,
settings, updater and release pipeline. It is **not renamed, uninstalled or
upgraded** when building Alera Native.

**Alera Native (GPUI)** is a separate experimental desktop application with
AppUserModelID `dev.leynier.alera.native`. The manual workflow template
`tool/release/workflows/alera-native-preview.yml` is ready for a separately
authorized installation in `.github/workflows`. It packages `AleraNative.exe`
with the existing `alera.exe` CLI sidecar in a Native-only ZIP. No Classic
updater is included, and no public Native release is performed. Both app
windows can run simultaneously; the shared Runtime Host remains Host-owned,
so do not send raw input from both UIs to the exact same PTY concurrently.

Fresh Native sessions live in `%APPDATA%\AleraNative` (on Windows) rather
than Classic's application data. If an earlier GPUI preview already saved
scratch drafts in `%APPDATA%\Alera\gpui-preview` and the new directory has
not been created, Native continues using the legacy GPUI-only directory;
**it does not delete or silently move drafts**. `ALERA_GPUI_STATE_DIR`
remains an absolute-path override for disposable instances.

For distribution and coexistence details see
[`docs/alera-desktop-editions-20261108.md`](../docs/alera-desktop-editions-20261108.md).

**Agent Profile launch (functional first pass):** The Projects sidebar can
list an existing Host's Agent Profiles, choose a profile, enter a task and
launch it in the currently registered Workspace. The existing CLI/Host
retains ownership of agent sessions and MCP injection; Native's new CLI
`--no-start` flag prevents implicit Host startup. The returned tab must be
corroborated by an authenticated Host Agent session list before attach.
See [the Agent Profile workflow and remaining MCP/GUI gates](../docs/gpui-native-agent-profile-20261108.md).

**MCP UI routing (first functional stage):** Native now registers a distinct
Host-authorized App window via the CLI's private JSON-lines `native-ui-bridge`
and can fulfill existing-file navigation, Explorer reveal, Workspace focus,
Terminal/Agent tab selection and basic Git Graph opening. Other UI actions
fail explicitly instead of falsely acknowledging a change. When Classic and
Native run together, MCP tools must specify the intended `windowId` (use
the **Copy Native MCP window ID** control). Details and verification:
[`docs/gpui-native-mcp-ui-20261108.md`](../docs/gpui-native-mcp-ui-20261108.md).

Native additionally handles MCP **compare_branches** through a bounded
read-only merge-base patch and MCP **create_workspace** through the existing
Host-managed workspace-add workflow. Success is acknowledged only after the
comparison is visible or the created Workspace has been authenticated and
selected in GPUI. MCP settings read/write still requires independent Native
settings persistence and remains unsupported rather than reporting false
success.

**Current MVP direction:** [GPUI three-pane workbench](../docs/gpui-three-pane-mvp-20261107.md) - **Projects on the left, Terminal (default) / basic Editor in the center, Explorer + Git on the right.** Terminal input now goes through the existing Host CLI; this is not a new PTY owner or full TUI attach. The older architecture/history sections below describe earlier phases.

**Explorer and Git (2026-12-24):** the Explorer, the Git changes list and the Git Graph follow Classic, including Git write actions. See the last section of the [Source Control and Git Graph parity notes](../docs/gpui-source-control-git-graph-parity-20261109.md) for the current rules and the remaining differences.

**Phone-driven terminals (2026-12-25):** while a phone drives a terminal, Native shows Classic's banner over it, pauses desktop input to it and follows the phone's grid. **Take Back This Terminal** and **Take Back All Terminals** send `terminal.reclaim` through the CLI `stream` bridge, so `AleraNative.exe` and its bundled `alera.exe` must come from the same build. With an older CLI, taking back fails with an error message and the terminal stream keeps working.

**Latest active work and verified integration status (2026-11-07):** [GPUI active work ledger](../docs/gpui-active-work-ledger-20261107.md). It records the reconciled Git inspector, per-tab close, Explorer tree, native Find/Replace and project content-search panels, scratch recovery, verified Rust tests, and remaining real-GUI acceptance gates. Earlier test counts below are historical snapshots, not the latest merged baseline.

This is an **experimental, independent Rust UI frontend**, not a replacement of the shipping Flutter desktop app. It is limited to Windows/macOS/Linux and does not affect the existing mobile application.

**Engineering handoff / detailed next steps:** [GPUI native desktop successor handoff](../docs/gpui-desktop-successor-handoff-20261107.md). Read this before extending the prototype: it records the verified code baseline, open safety issues, P0 Windows GUI/IME acceptance, prioritized tasks through release, and the required test evidence.

**Step-by-step engineering execution plan:** [GPUI detailed execution and acceptance plan](../docs/gpui-desktop-detailed-execution-plan-20261107.md). This is the current ordered task checklist (G0–G6), with commands, test cases, source touchpoints, stop conditions, dependencies and release gates. Do not treat it as evidence that the planned GUI/IME work has been completed.

## Native application icon (Windows)

The Native Windows executable now embeds **the exact same icon** as Alera
Classic: `windows/runner/resources/app_icon.ico` (Classic's `IDI_APP_ICON=101`).
`desktop_gpui/native_app_icon.rc` references that existing tracked asset
as resource ID **1**, which the GPUI Windows backend explicitly loads into
its window class. Classic keeps ID 101 in its own executable. The Windows
build script compiles the Native icon using the already locked
`embed-resource` dependency. The single icon group also serves Explorer
and shortcut icon index 0. Do not replace it with the default
GPUI/Rust icon or a re-drawn copy. Icon appearance is shared, but Native's
AppUserModelID, shortcut grouping, application data and lifecycle remain
separate from Classic.

When changing the Classic icon, rebuild Native to refresh its embedded icon.
After a rebuilt `AleraNative.exe` replaces an older preview, Windows Explorer
may cache the prior icon; restart the application and refresh the relevant
shortcut/taskbar pin before attributing a stale graphic to the binary.
macOS app-bundle icon packaging remains a separate distribution concern.

## Status bar

The status bar follows the Classic order: Local, the quota overview, pinned agent quotas and Refresh on the left, then Branch, Resource Manager, Keep Alive, Runtime and Management Agent on the right. It switches to Classic's roomier quota metrics at 1400 px and collapses the quotas into one summary below 500 px. Agent state counts are not shown there; each agent row in Projects carries its own state.

Hover Runtime or Resource Manager to peek at its panel, or click to pin it. The Runtime panel shows the Host and bundled versions, sessions and agents, with Refresh, Start, Stop and Update Runtime. The app starts the Host itself when it opens and none is running, and uses a running one as it is. A failed start opens this panel with the reason and **Try Again**. After Stop it stays stopped until you start it or open the app again. Showing status never starts a Host. Stop and Update first ask the Host for a soft stop, and only offer Force Stop after it refuses because work is still running. Classic's language-server chip is not available in GPUI yet.

Click Branch to filter, favorite or create branches. Right-click the Branch chip or any branch in that list to switch to it, pull, push, copy its name, rename it, compare its files with the current branch, or merge it into the current branch. A branch checked out elsewhere offers **Switch to Worktree** instead. Merge always opens a review first.

Action results appear as toasts in the bottom-right corner, as in Classic: at most three at once with later ones queued, each for four seconds, and clicks pass through them. Progress text and results the window already shows, such as a tab that opened, stay silent. Results from detached windows appear in the main window. Messages without a translation are shown in English.

## Scrolling in Settings

The page and the page list each show a scrollbar that stays visible whenever there is more to see. PageUp, PageDown, Home, End and the arrow keys move the page unless a text field or menu uses them, and Ctrl+PageUp or Ctrl+PageDown opens the previous or next page. The project list scrolls to its end before the page below it moves. In a short window the description and the jump buttons are left out so the settings keep their room.

`ALERA_GPUI_GRAPH_SMOKE_SUITE=settings-scroll` checks this in a hidden window, for every page and eight window and text sizes, with the wheel, the scrollbar and the keyboard. `ALERA_SETTINGS_SCROLL_SIZE=0` to `7` runs one size, so several can run side by side, and `ALERA_SETTINGS_CAPTURE_DIR` saves pictures when `terminal-visual-smoke` is built in.

## GPUI Bots

The expanded left sidebar shows **Bots** above **Projects**. Bots own their conversations, start and stop their Agents automatically and open as tabs in the main work area. `docs/classic-bots-v1.md` describes the behavior shared with Classic.

Open the detail view in the Management dock from the Management Agent header or **Projects → View Options**. The name, purpose, picture, Agent, order and worktree bookmarks are edited there.

Bots and their schedules are kept by the Host and shared with Classic and paired phones. Bots saved by earlier GPUI versions are imported once.

**Group Chat** and **Global Agents** in the icon bar at the far left open the same group chat and agent list as in Classic, including the lead settings, workers, questions with choices, and the read state shared through the Host.

File names in the messages of the group chat are links when the Host found the file. One file where the Agent works opens directly, at the line when the name has one; several files, or one that was only found in another project or worktree, are offered in a list. Files of the open worktree open in its editor, all others in a read-only tab beside the chat that names their project and worktree. The open worktree never changes.

What waits for the user comes first in the list of everyone who works, above the composer: open questions, Bots that ask for an approval in their own chat, and Agents that wait in their Terminal. A question can be answered right there with the same card as in the chat, or marked with **Not Needed** when the Host offers it. An older Host only tells of waiting Agents and the lead.

## Sidebar agent icons

Each running session shows as one icon below its worktree, with no limit: icons wrap onto further lines as the sidebar narrows. A badge marks working, waiting, blocked, interrupted and unread completed agents. Click an icon to open that session, hover it for the title and state, and use the chevron to open the detailed rows. **Projects → View Options → Show Agents As List** keeps one row per agent instead; that choice is saved with the GPUI sidebar layout.

Each project keeps its main checkout, the open workspace, pinned workspaces and every workspace with a terminal in its main list, together with their parents. The rest fold into **Not Active**, and archived workspaces fold into **Archived**, as in Classic. Both start folded, keep their state until GPUI closes, and open while a sidebar search is active. Nothing folds until the first terminal list arrives. GPUI goes by the terminals the Runtime Host lists, so a tab saved only in the database, without a Host session, does not keep its workspace in the main list.

The sidebar and the tab strip draw the agent as soon as it is known, before its first Hook. A tab created for an agent shows that agent from the start. An agent command typed into a plain terminal, such as `claude` or `codex`, is recognized from the processes running below the shell, usually within a few seconds, and the terminal icon returns when it exits unless a Hook still reports the agent. This identity is for icons only: state badges, notifications and agent controls still wait for the Hook. It needs a Runtime Host that sends `displayAgentType`; an older running Host keeps the previous behavior until it is restarted. An agent started inside an SSH session is not visible to the local process table.

## Host-backed Project Settings editing (S07/S08)

**Settings → Projects → Project Settings** reads the selected registered
ProjectConfig from the existing Runtime Host (default: the active Workspace's project). The safe summary
counts Worktree copy/setup rules and reports whether a prompt is configured,
without expanding command text, paths or project instructions. Choose
**Edit Project Settings** to explicitly open the Native editor for **Git
Hosting Provider** (Auto-detect, GitHub, GitLab, Azure DevOps), **New
Workspace → Prompt Append**, **Worktree Copy Rules** (From/To/Overwrite,
Add/Remove) and **Worktree Setup Commands** (multiline, Add/Remove).
Choose **Save to Host** or **Cancel**; there is no autosave and a new
Workspace clears the old edit state. Editing these setup commands does *not*
execute them immediately; they are used by later Worktree creation/setup.

The Host's `config-set` operation replaces the *whole* configuration.
Native preserves the exact Worktree copy/setup rules if untouched and
updates only explicitly edited fields. Copy paths must be relative to the
project, cannot traverse outside it, and are limited to 512 bytes each.
Commands are limited to 4 KiB each; each rule list is limited to 64 entries,
with a total Host config limit of 32 KiB. Unchanged shell command whitespace
and paths are preserved; empty setup-command rows are skipped on Save.
Native rejects unknown future schema keys and compares against a new Host
read before writing. It reports success only
after a subsequent Host readback matches the intended values. Because the
existing Host API lacks atomic ProjectConfig compare-and-set, a concurrent
Classic edit in the narrow interval between preflight and write is still a
known limitation; the form does **not** claim full cross-client CAS.

The complete config can contain sensitive Worktree Setup commands, copied
paths or project instructions. To keep it out of OS process arguments,
the updated `alera.exe` CLI accepts `project config-set --config-json -`
with a bounded UTF-8 document over **stdin**; Native uses this transport
exclusively and refuses to fall back to the old argv form if the installed
CLI is outdated. Build/update the Native-bundled Rust CLI together with the
Native frontend before using Save. No CLI/Host changes are applied to a
shipping Classic install automatically.

**Effective source and Use Repo File (S09):** The Native editor now uses
the same effective ProjectConfig resolver as the Runtime Host and explicitly
labels its source: **UI override**, **Repository alera.toml**, or **Defaults**.
`config-effective` is an additive CLI command; it does not change Classic's
legacy `config-show` semantics. When an override exists, **Use Repo File**
opens a second confirmation. Confirming removes *only* that project's Host UI
override via the existing `projectConfig.remove` action. The repo file is
never modified. The effective config is read back before success is reported.
If no repo file exists, the Host uses defaults; if `alera.toml` is invalid,
the form displays a warning without echoing parser text or its contents.

Both **Save to Host** and **Use Repo File** compare the current effective
config *and its origin* with what was loaded, and reject mismatched snapshots.
The Host still lacks atomic cross-client compare-and-set, so a concurrent
Classic update between the preflight read and mutation remains possible.
Older CLI sidecars without `config-effective/config-clear` fail explicitly;
package the matching updated CLI with Native. The real Windows GPUI/Host
round trip remains a release gate.

**Cross-project selection (S10):** Settings → Projects now shows a
bounded, scrollable list of *all* registered Runtime Host projects.
Choosing one changes only the Project Settings target; the Workbench's
active Workspace, Terminal tabs, Editor buffers and Git branch do not
switch. The first selection follows the active Workspace's registered
project (or the first registered project if that Workspace is not
registered). Each row includes the registered project name and path to
distinguish duplicates. All source reads, edits, Save to Host and
Use Repo File actions use the selected Project ID.

Switching settings projects is blocked while an edit draft exists or a
Host write is in progress. Explicit Save or Cancel unlocks selection.
A completed project switch clears the previous project's preview and
disarms any pending override-removal confirmation; stale async Host
read responses cannot populate a different project's form. When the
active Workspace itself changes, the Settings selection resets.
Deleted/unknown project IDs never become Host mutation targets.

## Terminal output pacing and redraws

The Host stream reader wakes the Workbench as soon as output arrives. The first output after a pause and the echo of typed input are drawn on the next frame, and only a sustained stream is limited to **Settings → Terminal → Output Refresh FPS**. Output behind an Editor tab does not redraw the window, and an unfinished DEC 2026 screen update is held for at most 150 ms. The status bar is a view of its own (`native_status_bar.rs`): it owns the quotas, resource readings and Runtime state, and a redraw of the Workbench reuses what it painted, except while one of its panels is open. A change in the bar still redraws the Workbench, because GPUI redraws every parent of a changed view. `docs/gpui-status-bar-view-20261230.md` explains the split and how to measure it, and the isolated smoke suite `status-bar` checks it. The right sidebar is a view too (`native_right_sidebar.rs`). It is rebuilt after every notification of the Workbench, but not for terminal output, a blinking cursor or a spinner outside it, which use `redraw_outside_panels`. See `docs/gpui-right-sidebar-view-20261231.md` and the smoke suite `right-sidebar`. Any animation redraws the whole Workbench, so new spinners must use `native_spinner`, which turns in ten steps per second from one shared timer. The isolated smoke suites `terminal-perf` and `terminal-latency` print redraw cost, processor use, echo latency, and flood time. Run them with a visible window, because a minimized window is not drawn.

## Selecting terminal text

A selection stays on its text while the terminal goes on printing, and moves up with it. It also survives scrolling with the wheel, Page Up and the edge of the view, so a selection can be longer than the window. `Copy` always gives the text as it was selected. The selection ends when a program changes or erases the selected text itself, when the text leaves the scrollback, when a resize lays the text out again, and when a full-screen program opens or closes. A program that erases a line and prints it again keeps the selection when the text is back within half a second. `terminal_text_anchor.rs` finds the text again. The isolated smoke suite `terminal-select` drags over real painted rows while output arrives and reads the highlight back from the picture.

## Native terminal scrollback (Windows / macOS / Linux)

**Settings → Terminal → Advanced → Scrollback Lines** now changes the *real*
Alacritty VT history ring in Native. Default **10,000 lines** (Classic's
first-run default); valid **100–200,000 lines**. Use the presets or 100-line
fine adjustment. Changes are CAS-saved in the independent
`native-settings-v1.json` and immediately applied to all open terminals,
including both split panes, without stopping their Host PTY sessions.
New/replaced tabs, workspace switching, Host stream snapshots and screen resets
reuse the selected cap.

Use **Shift+PageUp / Shift+PageDown** or the up/down history toolbar icons in
either terminal pane to browse and return to live output. Full-screen
alternate-screen TUIs keep their normal shortcuts. This feature does not
change the Host's **byte-based** scrollback retention or overwrite Classic's
Flutter preferences; history older than the Host's retained data cannot be
restored into a newly attached Native screen. The mouse wheel scrolls
the same history. Rust model tests and Native Windows binary checks
pass; interactive GUI acceptance remains pending.

## Run

Use the Rust 1.98 toolchain and platform graphics development tools; for Windows, native GPUI builds may additionally require the Windows SDK `fxc.exe` shader compiler.

```sh
cargo run --manifest-path desktop_gpui/Cargo.toml -- <path-to-a-project>
```

```sh
cargo test --manifest-path desktop_gpui/Cargo.toml --no-default-features --lib --locked
cargo check --manifest-path desktop_gpui/Cargo.toml
cargo build --manifest-path desktop_gpui/Cargo.toml
```

Fast, headless model tests (no GPUI renderer or graphical environment):

```sh
cargo test --manifest-path desktop_gpui/Cargo.toml --no-default-features --lib
```

The startup argument is optional. Without a path, the frontend restores the
most recently opened workspace when possible, otherwise uses the current
directory. Preview tab order, active file and the Explorer directory survive
restart, but file contents are always re-read from disk and remain read-only.
The left **Projects** sidebar has **Recent workspaces** and **+ Open**. The latter
uses GPUI's native operating-system folder picker, without installing an
additional dialog dependency. Up to 12 existing canonical workspaces are
remembered, newest first. Switching restores the destination's own preview
tabs and Explorer directory, and does not change the source project.

On workspace changes, the GPUI frontend discards its read-only local terminal
preview tabs (not Host-owned PTYs) and ignores outstanding read/list results
from the previous workspace. The Runtime Host session list remains global
and is explicitly marked **all workspaces**: this is not a workspace-scoped
Host session-ownership or permission migration.

New Native state lives in `%APPDATA%\AleraNative` on Windows, an independent
Application Support directory on macOS, or XDG State on Linux. Existing GPUI
preview state is retained as a legacy fallback. It does not
modify the project or the production RuntimeStore.

For isolated smoke tests, set `ALERA_GPUI_STATE_DIR` to an absolute
directory so no existing user state is touched.

The **Check Host** button reads the status of the *existing* Alera Runtime
Host through the shipping `alera` CLI, not through a new host implementation.
Place `alera.exe` next to the GPUI executable, or set `ALERA_CLI_PATH` to
the absolute path of the installed CLI. `ALERA_RUNTIME_DIR` is honored in
the same way as the CLI. The probe is asynchronous, bounded to 5 seconds,
and never starts a host or handles RPC tokens itself.

The left Projects sidebar lists **existing** Runtime Host sessions via the
experimental Rust CLI's `terminal --no-start --json list`. Click a session
to open a local preview tab and retrieve the latest 8 KiB of output, or click
`Read more` to read the next chunk. `Reconnect` refreshes the list while
preserving local preview tabs. Output is rendered as a bounded plain-text
transcript (48 KiB), with ANSI, OSC and DCS escape sequences removed. It
also offers a **VT screen** rendering mode backed by the Rust `vt100`
parser. The VT screen is the default; click `Text log` / `VT screen` to
switch between the current 80-column, 24-row terminal screen and the
sanitized historical text transcript. The parser understands cursor movement,
clearing, scrolling, alternate-screen applications and Unicode. Its screen
state is kept independently per preview tab, with a bounded 240-row
scrollback. Terminal control strings are interpreted locally instead of
being sent to the GPUI text widget.

The default VT screen now renders **ANSI 16-color, 256-color, and 24-bit RGB
foreground/background** attributes through native GPUI styled text ranges.
It also renders reverse video, bold, italic, underline, and an explicit
visible cursor cell. Bounded adjacent runs are merged to avoid allocating
an individual GPUI view for each character. Wide Unicode glyphs do not
duplicate their terminal continuation cells. The dark-theme default
foreground/background and xterm-indexed palette are used for unset colors.

The **VT screen itself remains output-only**; a separate native command input
can explicitly send text/Enter to a selected Host session through the CLI.
The terminal is still not feature-complete: clickable selections, selection copying,
full raw keyboard/TUI input, verified Chinese IME behavior,
accessibility, and Host PTY resizing/attach leases have not been migrated.
Local VT preview dimensions are not advertised to the existing Host, so
programs should not assume the displayed panel matches their allocated
PTY size. Colored cells and workspace switching passed earlier model tests, a Windows
native check/build, and an isolated Host plus process-alive smoke. That
earlier smoke is not acceptance for the P0 editor safety slice below.
Native pixel-level color and glyph placement parity still needs visual UI
testing. Live mouse, Zhuyin IME, multi-DPI, macOS or Linux GUI, remote
Actions, and a default-product switch remain **NOT RUN**.

An active terminal preview automatically checks for new output every 1.5
seconds by default. The sidebar also refreshes the Session list every 15
seconds. Only a single polling timer runs per GPUI window. Click `Auto: Off`
to pause automatic transcript updates without closing the existing
terminal; `Read more` remains available manually. Transient read failures
use capped exponential backoff, and responses from closed/reopened tabs or
replaced Host session identities are discarded.

For the live-host Windows integration regression, build the CLI from this
branch and run:

```powershell
$env:ALERA_GPUI_TEST_CLI = (Resolve-Path 'rust/target/debug/alera.exe').Path
# Optional: also smoke-run the GPUI .exe against the isolated test Host.
# $env:ALERA_GPUI_TEST_APP = (Resolve-Path 'desktop_gpui/target/debug/alera-gpui-desktop.exe').Path
cargo test --manifest-path desktop_gpui/Cargo.toml --no-default-features --test live_runtime_host -- --ignored --nocapture
```

This test creates its **own** temporary Runtime Host and short-lived PTY
fixture. It does not use your Alera production Runtime directory or
credentials. It verifies the authenticated CLI list/read/cursor behavior
and the `--no-start` safety guard before and after Host termination.
When `ALERA_GPUI_TEST_APP` is set, it additionally launches the real native
GPUI executable against that isolated Host for a process-survival smoke test;
this is not a GUI click, terminal input or pixel-level rendering validation.

**Important:** For terminal list/read/write you must use an Alera CLI with
this experimental branch, which adds the fail-closed `--no-start` option.
An older CLI lacking that flag will return an error and GPUI will not
start the Host as a fallback. The usual CLI default remains unchanged.

## Experimental native text editing (Phase 2, first slice)

Open a UTF-8 file from Explorer and click **Edit** above the preview.
The GPUI editor accepts native keyboard input through GPUI's
`EntityInputHandler`, including UTF-16 IME marked text and committed text.
It supports Unicode-grapheme Left/Right and Backspace/Delete, Enter,
Select All, clipboard copy/cut/paste, and explicit **Save** or Ctrl/Cmd+S.
Native editing now also supports **Undo** (Ctrl/Cmd+Z) and **Redo**
(Ctrl+Y / Ctrl+Shift+Z / Cmd+Shift+Z), with clickable status-bar actions.
Up/Down preserve a preferred Unicode-grapheme column across shorter lines;
Shift+arrows and Shift+Home/End extend selections in either direction.
Selected text and selected newline boundaries have visual highlighting,
and active IME composition is underlined. Click and Shift+click now use
GPUI's native font shaping to set or extend a selection at the nearest
displayed grapheme boundary, and dragging within the editor selects
across lines (including backwards). The caret is painted as a narrow
overlay rather than inserted into the text, so later glyphs do not jump.
Keyboard navigation, editing, and Undo/Redo now request minimal
vertical scrolling to keep the active caret line in the viewport.
While the left mouse button is held, dragging at the scroll region's
upper/lower edge continuously scrolls by at most one 19px row per 40ms
tick. The scroll loop stops on mouse release, at the file's scroll
boundaries, or after a 10-second fail-safe if the OS loses mouse-up.
The editor now uses GPUI's native uniform-height virtualized list: only
the on-screen rows are constructed and shaped, rather than truncating
the document at 600 lines or creating every row in the GPU tree.
Ctrl+Home / Ctrl+End (Cmd+Up / Cmd+Down on macOS) navigate to document
start/end; adding Shift extends selection to either boundary.
An initial file-backed EOF caret is revealed on the first paint.
Undo history is in-memory, limited to 64 steps and 4 MiB, and is not
recovered after a restart.
IME composition changes count as **one** undo transaction, not separate
changes for each candidate/preedit update.
Only `Save` writes back to the original source file. It validates workspace
containment and compares the current disk contents to the original snapshot;
external edits cause a conflict instead of silently being overwritten.

File-backed unsaved edits are recovered on **Edit** after an app restart.
Committed edits are written atomically to the experimental local
`gpui-preview/editor-drafts` state directory. The draft includes the
unmodified original text to recognize external edits even across restarts.
**These drafts are local plaintext, not encrypted**; do not use this
experimental editor for secrets. The draft is cleared after a successful
source save, or after clicking **Discard** and **Confirm discard**. An unsaved
editor blocks switching workspace or opening a different file until saved
or explicitly discarded. IME preedit is not written to drafts.

This is a **limited editor surface**, not the shipping IDE editor:
documents are still capped at 256 KiB. The native editor can now
scroll and navigate **all** lines within that file-size limit;
the separate read-only *preview* still has its earlier 600-line limit.
GPUI now derives pointer hit-tests and IME candidate rectangles from the
same font shaper and scroll clipping bounds used to paint each line. An
offscreen caret does **not** yield a fabricated candidate rectangle.
**The virtualized viewport, geometry and auto-scroll have passed
compile/unit checks, not real mouse/IME acceptance tests.**
Headless `cargo test --manifest-path desktop_gpui/Cargo.toml --no-default-features --lib --locked`
covers the P0 library decisions: fixture indexing through 5,000 lines,
grapheme-bounded copy, IME cancel versus one undo step, fail-closed save,
plaintext draft recovery across two workspace roots, dirty open and
workspace-switch refusal, stale terminal replies, and pointer hits that
use only the current visible-line geometry. A hit outside that range does
not move the caret, the selection, or document bytes. The GPUI window only
presents those decisions. Dragging
across the editor window boundary, variable-height/soft-wrapped rows,
BiDi layout, syntax highlighting, completion, and verified Traditional Chinese IME
candidate behavior are still pending. Editing and draft persistence run
on the GPUI thread, which requires profiling before full-scale adoption.

## Current scope

- Native **Quick Open** (Ctrl/Cmd+P or Explorer button): asynchronous
  read-only workspace-wide bounded file indexing, case-insensitive Unicode
  fuzzy filename/path search and click-to-open with canonical path recheck.
  Include Git-ignored files is a remembered local choice with its own bounded
  index; the excluded directory names of Settings still apply. A pasted full
  path (quotes and `file://` links included) opens a file in its default
  application or a folder in the system file manager.
  Excluded directories and symlinks are left out; long-running scans and
  replaced-workspace results cannot cross workspace boundaries. Live IME
  candidate placement and keyboard-first result navigation remain unverified.
- Native **Source Control**: every repository in the workspace, with Classic's changes list, commit form, submodule rows and Git Graph. See `docs/gpui-source-control-git-graph-parity-20261109.md` for the current behavior and the remaining differences.
- Native GPUI window with dark workbench layout.
- Bounded, read-only file browsing with explicit root containment; no shell spawning.
- Read-only UTF-8 file preview, limited to 256 KiB / 600 lines.
- Editor text encodings: detected or chosen from the file bar (UTF-8, UTF-16, Big5, GBK, Shift JIS and others) and kept on save; a save that would lose characters is refused.
- Markdown and Mermaid preview in its own tab, following unsaved edits: formulas, diagrams, local images, search, links to other documents (click shows the section, Ctrl/Cmd+click opens the file) and copying with formatting. Formatted HTML copy is Windows only; other systems copy plain text.
- Opt-in native GPUI file editor with all-lines virtualized display,
  guarded disk saves, Unicode/IME input and local crash-recovery drafts
  (experimental, not production).
- Up to 24 read-only file preview tabs: reuse, activate, close and reload without writing the source. Right-click a preview tab (including a supported native PDF/Office preview) to open its file with the system default application or reveal it in the file manager, without changing the active pane or converting the preview into an editor. The same menu can show file history or compare the clicked preview with HEAD or a selected local branch, only for a normal file in the active Git worktree.
- Explorer refresh button and folder-up navigation.
- With a selected read-only Primary preview, right-click its tab to split left/right/up/down, even when it is the only tab in Primary. The document remains visible and the newly confirmed Host terminal takes sibling focus. A split with only a preview in Primary keeps that document open for session recovery; on restart the layout hint can display only the same independently restored document with an authenticated, restored sibling. The command palette's Split Right and Split Down commands use the same selected preview and create the same Terminal sibling. No additional split is offered once the sibling exists; stale preview selections cannot receive a delayed terminal placement. Pending terminal actions identify the original workbench group, not its screen position: closing and recreating a split cannot inherit an old action, even if the same tab is moved back into it. Existing saved two-pane layouts still restore the axis and order.
- Persistent read-only preview navigation and last-workspace recovery.
  On Windows, native document preview workers and actions bind to the selected
  tab instance in the primary viewport. Reopening the same path creates a new
  instance, preventing a delayed failure or cancel action from closing it.
  Independent native document preview slots in split panes are not yet exposed.
- Native folder selection and a bounded recent-workspace picker, with
  per-workspace read-only tab restoration and stale terminal reply rejection.
- Background, read-only Runtime Host status probe through the shared CLI.
- Host-owned terminal session list, eight local transcript preview tabs,
  cursor-based incremental reads, VT screen with ANSI cursor/erase/alternate
  screen handling, ANSI RGB/indexed colored cells, cursor highlight,
  Text log fallback and explicit manual reconnection.
- Reuses `alera-core::git::current_branch` for Git branch metadata.
- No Flutter or Dart VM. HTML previews use the system WebView2 runtime on
  Windows and WKWebView on macOS; Linux opens previews in the default browser.
- Read-only preview and terminal surfaces never write files; only explicit
  native editor **Save** may update its selected workspace text file.

Items above that call the editor, terminal or Git read-only describe earlier phases. Native now has an interactive terminal, split panes, Git changes with write actions, the Git Graph, merge conflict resolution, GitHub pull requests, Agent Profiles, settings, Quick Open, the command palette, and MCP control of its window.

**Still open:** debugging, plugins, a language-server status chip, a desktop tray outside Windows, hands-on acceptance of the macOS and Linux windows, and full parity with Classic. The [feature tracker](../docs/gpui-feature-completeness-tracker-20261112.md) lists what was checked by hand. Preview navigation and local editor
recovery are independent of Terminal/Host state. Future features should use existing Alera Rust
sidecar/runtime contracts, not be reimplemented directly in GPUI views.

## Verification

- Windows: `cargo check --all-targets` and debug `cargo build` passed with GPUI 0.2.2.
- Headless tests: 71/71 passed (navigation, workspace switching and recent
  workspace history, UTF-16 and Unicode grapheme edits, bounded undo/redo,
  shaped pointer grapheme snapping, cross-line reverse drag selection,
  clamped mouse-edge auto-scroll and invalid scroll viewport rejection,
  UTF-8 indexed rows beyond line 600, document-boundary navigation/selection,
  trailing newlines and regenerated indices after Undo,
  multi-line selection, IME composition transaction handling, draft recovery and
  conflict-safe file saves, persistence, path containment,
  file limits, tabs, reload, terminal cursor, auto-poll backoff, stale
  response handling, VT100 screen, ANSI 16/256/RGB colors and inverse,
  wide Unicode, alternate screen, ANSI filtering
  and CLI parsing) with
  `--no-default-features --lib`.
- An opt-in Windows test passed against a real isolated Host and CLI: Host
  startup, session creation, authenticated list, incremental cursor reads,
  and fail-closed `--no-start` when the Host is absent or terminated.
- The same isolated Host regression passed with the freshly built GPUI
  executable running concurrently, without unexpected process exit or Host
  replacement; both test-owned processes were stopped after verification.
- The updated GPUI executable was also smoke-launched independently:
  nonzero Win32 window handle, empty stderr, test process cleaned up.
- A two-launch smoke run using an isolated `ALERA_GPUI_STATE_DIR`
  confirmed valid native Windows window handles, empty stderr, last-workspace
  persistence and correct workspace restoration when restarted from another
  working directory. Both test-owned processes were terminated afterward.
- This is **not** a visual/UI-automation pass, a release artifact or cross-platform binary parity claim.
- `.github/workflows/gpui-desktop.yml` defines separate experimental model and Windows build checks. It does not change Flutter release jobs.
- The experimental CI includes a Windows CLI parser check and isolated
  live-Host integration regression. CI jobs have not run remotely.

## Architecture

```
GPUI presentation (desktop_gpui/src/main.rs, native-ui feature)
       ↓
Read-only workbench model and preview session (desktop_gpui/src/lib.rs)
       ↓
Alera's shared Rust core (rust/alera-core)
       +
Read-only status via installed Alera CLI -> existing authenticated Runtime Host
```

The new frontend intentionally uses a **separate Cargo workspace** so that production Flutter desktop, mobile and terminal-host builds keep their current dependency graph and lockfile. When the native UI matures, connect it to existing runtime-host APIs using narrow capability ports. Do not bypass existing runtime ownership, security or request conventions.

## Performance verification before broader migration

Measure 10k/100k file entries using virtualized rows, 100k-line text (scroll/paint), PTY output stress, Git diff redraw and startup/idle CPU + RSS. Include Windows DirectWrite, macOS IME, HiDPI/multi-monitor and Linux X11/Wayland coverage. This preview is not a performance claim.

### Local Execution Plans overview

Select **Projects → View Options → Execution Plans** while a registered workspace is open. The read-only panel shows draft, approved, and rejected counts. Select **Review stage details** to step through the 24 most recent policies for that workspace, showing policy status, stall handling, stage order, and fallback counts. It omits run IDs, plan titles, profile names, commands, and execution history. Older compatible Hosts show draft, approved, and rejected counts instead. Refresh to read the current local snapshot. An unregistered workspace, an unavailable Host, and a registered workspace without plans are distinct. The existing local App bridge cannot approve, reject, or run a plan through this view.

### Local Agent Usage Profiles
In Agent Usage, select **Load Usage Profiles** for the selected period. The running same-user local Runtime Host supplies bounded profile totals via the app-authenticated bridge; an older or unavailable Host falls back to the existing provider summary without displaying guessed profile totals. Default and numbered profile names do not disclose identity. Numbers describe the local profile order for that result, not an account ID. Missing, partial, empty and unpriced data are distinguished. Profile estimates use already-cached prices or provider records; this action does not download pricing, start a Host, call an agent, persist the response, or send usage elsewhere.

Local Agent Usage can also group recorded tokens and known estimated costs by a closed public model-family list. Custom or unrecognized identifiers remain in a provider's Other/Unknown bucket; model rows do not represent distinct session counts. The model breakdown stays local and uses cached pricing only.

### Configuration Sync: local review only

In Settings → Configuration Sync, **Review local preferences** reads the existing
local Host's saved/default/unreported preference counts across allowlisted
General, Terminal display and Editor fields. It does not read or send a Cloud
document and does not retain preference values. Missing fields on older Hosts
are not treated as defaults. The optional Cloud-configured indicator is local
Host metadata, not an online/account or sync-state check. GPUI does not upload,
download or apply Cloud configuration from this page.

**Compare with local backup** compares saved preferences with the single local
snapshot the Host retained before applying configuration for the current account.
It shows only differing-field counts, not actual values or remote revisions.
It does not restore the backup or contact the configured server.
