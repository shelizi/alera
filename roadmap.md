# Alera Roadmap

This status applies to desktop 0.91.74, Android 0.68.1, and Runtime Host 1.37.7. See the [to-do list](todo.md) for what is next and what comes later.

| Area | Current status |
|---|---|
| Group Chat and lead | Available. Dispatch work to local agents, track it on cards, answer questions, check reports, and accept assignments. The Host keeps standing rules, to-dos, and reminders. [Group Chat](docs/classic-bots-v1.md#group-chat) |
| Quota and provider selection | Available for supported providers. The lead can read quota windows and estimates, follow a configured dispatch order, and fail over according to the lead order. [Agent quotas](docs/agent-quotas.md) |
| Branch integration | Available. Merge batches track verification, review, and test checks against branch tips. The workbench also provides diffs, staging, and conflict resolution. [Merge batches](docs/management-agent-bots.md#merge-batches) |
| Desktop workbench | Available on Windows x64 and Apple silicon macOS. Linux can run from source. The desktop includes Git worktrees, Host-backed terminals, local editing and language navigation, and an Editor Assistant. [Desktop workbench](readme.md#desktop-workbench) |
| Remote work | Available through a self-hosted server and approved computers. Supported Hosts can dispatch to a chosen remote computer, send follow-ups, and review shared results. [Peer access](docs/peer-access.md) |
| Android and browser | Android is published. The browser client is a self-hosted prototype. Management actions depend on Host capabilities and paired-device permissions. No iOS app is published. [Android](mobile/readme.md) · [Browser](web_app/readme.md) |
| External agents | Trial and off by default. A self-hosted server and explicitly shared projects are required. [External agents](docs/external-agents.md) |
| Native GPUI desktop | Experimental source tree. No public release. |

## How to read the tables

Difficulty and utility are estimates on a scale from 1 to 5. Difficulty measures implementation effort, and utility measures how useful the feature is in day-to-day work.

| Status | Meaning |
|---|---|
| Shipped | The core behavior is available in the described release or deployment. |
| Partial | A usable foundation exists and the notes identify the remaining scope. |
| Planned | The behavior is still on the to-do list. |

See the [to-do list](todo.md) for the Next and Later groups.

## Group Chat & Lead

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Group Chat and work cards | 4 | 5 | Shipped | One conversation across projects, with question cards, reports, a waiting list, and separate review and acceptance. [Group Chat](docs/classic-bots-v1.md#group-chat) |
| Lead and local worker dispatch | 5 | 5 | Shipped | The lead can assign work to installed agents in separate worktrees and follow agents the user started. [Worker dispatch](docs/classic-bots-v1.md#delegating-to-an-agent) |
| Quota-aware dispatch | 4 | 5 | Shipped | Dispatch Order and Lead Agent Order use eligible providers, quota readings, and failover. Estimated usable time depends on recent readings. [Agent quotas](docs/agent-quotas.md#lead-quota-checks-and-thresholds) |
| Standing rules | 3 | 4 | Shipped | The Host keeps user rules so the lead can carry them into a new conversation. [Standing rules](docs/lead-new-conversation.md#standing-rules) |
| Lead to-dos and reminders | 3 | 4 | Shipped | Host-stored to-dos and countdown or scheduled reminders in Group Chat. [Group Chat](docs/classic-bots-v1.md#group-chat) |
| Checked merge batches | 4 | 5 | Shipped | Required verification, review, and test checks are recorded against each branch tip. [Merge batches](docs/management-agent-bots.md#merge-batches) |
| Mermaid and chat cards | 3 | 4 | Shipped | Chat renders Mermaid diagrams and structured cards. [Diagrams and cards](docs/management-agent-chat-visuals.md) |
| Editor Assistant | 3 | 4 | Shipped | Open with Ctrl+I or Command+I and review a proposed edit before applying it. [Editor Assistant](docs/chat-editor-context-20261231.md#editor-assistant-and-ctrli-rules-shared-by-both-apps) |
| Send text from a confirmation card | 2 | 4 | Planned | Send text to the agent from the card itself. |
| Chat and settings UI cleanup | 3 | 4 | Planned | Simplify the existing chat and settings workflows. |
| Quota pacing and worker handoff | 4 | 5 | Partial | Quota estimates, thresholds, and lead failover exist. Pacing and handing an active assignment to another worker remain open. [Agent quotas](docs/agent-quotas.md#lead-quota-checks-and-thresholds) |
| Combine agent reports before waking the lead | 3 | 4 | Planned | Coalesce worker reports into fewer lead turns. |
| Follow-up work from task dependencies | 5 | 5 | Partial | Workspace orchestration has dependency-aware scheduling. Reuse that workflow for follow-up work in Group Chat. [Orchestration](docs/orchestration.md) |
| Bot chat read state across devices | 3 | 4 | Planned | Sync read state for individual Bot conversations. |

---

## Remote & Multi-computer

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Cross-computer dispatch | 5 | 5 | Shipped | Compatible Hosts on a self-hosted server support dispatch to a chosen computer, follow-ups, and result review. [Peer access](docs/peer-access.md) |
| External agents | 5 | 4 | Shipped | Opt-in trial for explicitly shared worktrees through a self-hosted server. Off by default. [External agents](docs/external-agents.md) |
| Browser client | 5 | 4 | Partial | The self-hosted prototype supports Group Chat, terminals, workspaces, files, and Git changes. See [current gaps](web_app/readme.md#known-gaps). |
| Self-hosted account administrators | 4 | 4 | Partial | Operator tools can create accounts and reset passwords. Account administrator roles remain planned. [Private server administration](cloud/deploy/private/README.md#optional-web-admin-rwd--pwa) |
| Quota-aware cross-computer dispatch | 5 | 5 | Planned | Choose a computer using provider quota across Hosts. |
| Headless Linux Host container | 4 | 4 | Partial | The standalone Host runs without the desktop UI. A supported container setup remains planned. [Runtime Host](docs/architecture.md#cli-sidecar) |
| Load-based work sharing | 5 | 4 | Planned | Share assignments among eligible computers based on load. |
| Set up a project from Git on another computer | 4 | 4 | Planned | Set up a project on an eligible peer computer from its Git repository. |

---

## Agent Integration

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Agent auto-detection & registry | 3 | 5 | Partial | Installed CLIs of the supported agents are detected and offered in the new-tab menu, with managed hooks, icons, and user-declared managed/command profiles; the registry is a fixed set, so other CLIs are not detected |
| Agent status tracking | 3 | 5 | Shipped | Real-time idle/active/waiting/blocked/done state with visual dots per worktree |
| Agent lifecycle hooks | 4 | 4 | Shipped | Fire hooks when agents start/stop; relay for inter-process communication |
| Agent awake service | 2 | 3 | Shipped | Prevent system sleep while agents work (caffeinate / lid-sleep) |
| Managed agent profiles & trust controls | 2 | 3 | Shipped | User-declared profiles with adapter-specific model, permission, sandbox, trust, clone, default, and command-preview controls; command mode remains for advanced or unsupported options |
| Agent interrupt intent | 2 | 4 | Partial | Interrupted runs are detected and surfaced in status, and a running agent can be interrupted from Global Agents or the group chat; agents do not all confirm the interruption |
| Orchestration between agents | 5 | 5 | Shipped | Inter-agent messaging with push-on-idle delivery, task DAG, dispatch with circuit breaker, decision gates, coordinator loop (`alera orchestration`) |

---

## Terminal

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Terminal search | 2 | 5 | Shipped | Literal, case-insensitive search across bounded scrollback with match navigation and `Mod+F` |
| Terminal session persistence | 4 | 4 | Shipped | Runtime host checkpoints, bounded scrollback restore, PTY detach across app restart; live processes survive desktop app restarts while the Host is running |
| Terminal quick commands | 2 | 3 | Planned | Shortcut palette for frequently used terminal commands (mobile Terminal Quick Keys are local accessories, not this feature) |
| Floating terminal panel | 3 | 3 | Planned | Floating, resizable terminal overlay with window controls |
| Terminal ligatures | 2 | 2 | Planned | Font ligature support in terminal rendering |
| Ghostty settings import | 2 | 2 | Planned | Import terminal settings from Ghostty config files |
| Terminal stream protocol | 4 | 3 | Shipped | Mobile companion streams terminal I/O over the runtime WebSocket gateway; desktop uses the host socket protocol |
| Tab cycling & reopen closed tab | 2 | 4 | Partial | Next/previous tab and go-to-tab 1–9 shortcuts ship; managed worker tabs can reopen when a session can resume, and general workspace-tab reopen remains open |

---

## Editor & Files

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| File Explorer panel | 4 | 5 | Shipped | Tree-based file browser with virtual rows, git-ignored toggle, inline rename |
| Code edition with LSP support | 5 | 5 | Partial | In-app editor with syntax themes, find and replace, undo/redo, and autosave; language servers provide definition, implementation, and references for eight languages; completion, hover, rename, and diagnostics are still open |
| Markdown editor | 4 | 3 | Planned | WYSIWYG markdown editing with toolbar, slash menu, code blocks, tables, mermaid |
| Markdown viewer | 2 | 3 | Shipped | View rendered markdown files in workspace tabs |
| Open in with other softwares | 2 | 4 | Partial | Open workspaces and files in Zed or VS Code, folders in the OS file manager, terminals in a native terminal, and the repository in the browser; no Cursor or custom editor launcher yet |
| Autosave | 2 | 4 | Shipped | Optional idle editor saves with a bounded delay and conflict-safe writes |
| Editor scroll restore | 1 | 3 | Partial | Scroll position and selection come back when returning to an open editor tab; they are not kept across app restarts |
| External file watch | 2 | 4 | Partial | Explorer and source-control file watches are live; editor reloads/conflicts on external disk changes; no full prompt-to-reload product surface yet |
| PDF viewer | 3 | 2 | Shipped | Render PDFs with inline tabs and in-document search |
| CSV viewer | 2 | 2 | Planned | Tabular display for CSV/TSV data |
| Jupyter Notebook viewer | 3 | 2 | Planned | Render `.ipynb` files with cell outputs |
| Image viewer | 2 | 3 | Shipped | Image display with secure preview, zoom, and pan controls |
| Mermaid viewer | 2 | 2 | Shipped | Standalone rendered mermaid diagram viewer in tabs |

---

## Search

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Search panel | 3 | 5 | Shipped | Text search and replace across workspace files with include/exclude patterns |

---

## Source Control & Diffs

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Diff panel | 4 | 5 | Shipped | Side-by-side and unified diff view with file tree navigation |
| Diffs per file | 3 | 5 | Shipped | File-level diff view with line stats |
| Diffs global | 3 | 4 | Shipped | Aggregated diff across all changed files |
| Git status with operations | 4 | 5 | Shipped | Staging, commit, pull, push, discard with full UI |
| Submodule inspection | 3 | 4 | Shipped | Lazy one-level read-only status and diffs; parent actions remain scoped to changed gitlinks |
| Commit and PR messages with AI | 3 | 4 | Shipped | AI-generated commit messages and pull request titles/descriptions |
| Conflict view and resolver | 4 | 4 | Shipped | Merge conflicts are listed file by file, with accept current/incoming, a comparison, and manual editing before the merge is completed or aborted |
| Conflict resolution with AI | 4 | 3 | Shipped | AI Assist suggests a merge for a text conflict, which is reviewed before it is applied |
| Git history panel with graph | 4 | 4 | Shipped | Collapsible Source Control commits section with HEAD/upstream graph and commit diff tabs |
| Git Graph button beside the branch | 2 | 4 | Planned | Add direct access beside the branch control. The graph already opens from Source Control. |
| Diff annotations & inline comments | 4 | 3 | Partial | Hosted review diffs support inline threads and replies. General annotations for local diffs remain planned. [Hosted reviews](docs/mobile-hosted-reviews.md#review-comments-and-fixed-commit-comparison-previews) |
| Send diff annotations to agent | 3 | 4 | Planned | Send annotated diffs directly to agents for action |
| Image diff | 3 | 2 | Shipped | Side-by-side before/after image comparison for binary diffs |

---

## Integrations & Providers

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Pull requests panel | 4 | 4 | Shipped | Create, edit, comment (markdown), toggle draft, and merge reviews per worktree on GitHub, GitLab, and Azure DevOps; GitHub native stack discovery, workspace-driven PR creation, linking, and atomic merge are included |
| Checks panel (CI/CD) | 4 | 4 | Shipped | CI checks grouped by status with drill-down details on GitHub, GitLab, and Azure DevOps |
| GitHub Projects integration | 4 | 3 | Planned | Full project board with columns, cards, filtering, inline editing |
| Linear integration | 4 | 2 | Planned | Linear SDK, issue workspace, item drawer, team selection |
| Alera account identity | 4 | 4 | Shipped | Optional Google and GitHub sign-in, linked verified identities, rotating Alera sessions, runtime ownership, mobile enrollment, and account deletion |
| Multi-account support | 3 | 3 | Partial | Mobile retains multiple Alera account sessions; desktop provider-account switching and multiple simultaneous runtime identities are not implemented |

---

## Workspace & Navigation

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Quick Open / Command Palette | 3 | 5 | Shipped | Fuzzy file search with optional git-ignored files and pasted full paths, plus a command palette for actions |
| Worktree navigation history | 2 | 4 | Shipped | Back/forward navigation stack between worktrees |
| Worktree sleep/wake | 3 | 3 | Shipped | Sleep removes tabs/layout and terminates terminals while keeping branch/files; desktop and mobile |
| Worktree comments & metadata | 2 | 3 | Partial | Rename, pins, tags, and parent/child relations ship; freeform comments and issue links do not |
| Worktree multi-selection | 2 | 3 | Planned | Select multiple worktrees for batch operations |
| Worktree manual ordering | 2 | 3 | Shipped | Manual sort with drag-and-drop in the sidebar; the order is stored by the runtime host |
| Smart workspace naming | 2 | 3 | Partial | Prompt-driven creation generates the workspace and branch name; manual creation still needs a name |
| Prompt-driven workspace creation | 4 | 4 | Shipped | Create a managed workspace from a prompt with project, branch, parent workspace, agent profile, and deferred setup preserved across desktop and mobile |
| Workspace cleanup dialog | 2 | 3 | Planned | Bulk cleanup of stale worktrees |
| Status bar | 2 | 4 | Partial | Agent quota and Resource Manager status-bar controls ship; general SSH/ports/disk status remains unavailable |
| UI zoom controls | 1 | 3 | Planned | Zoom in/out/reset for the entire UI |
| Global file drop | 2 | 3 | Partial | OS files can be dropped into terminals, the Explorer, and chat composers; dropping onto the editor is still planned |

---

## Kanban & Task Management

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Kanban panel | 3 | 3 | Partial | Group Chat offers a worker board by status. General-purpose task lanes and drag-and-drop remain planned. [Group Chat](docs/classic-bots-v1.md#group-chat) |

---

## Automations

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Automations system | 4 | 4 | Shipped | One-time and cron schedules run by the runtime host, with revision approval, precheck, retries, overlap rules, and run history; desktop, mobile, web prototype, and CLI |

---

## Activity & Notifications

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Activity feed | 3 | 5 | Shipped | Global Agents lists agents of all projects by attention, with finished turns and a read state shared by desktop and mobile through the runtime host |
| Notification system | 3 | 4 | Partial | Native desktop notifications plus opt-in FCM mobile push for attention, done, orchestration, and terminal-exit events with tap routing; desktop tray and pending-review badges are available, along with opt-in Android background notices. [Android notices](docs/android-background-notices.md) |
| Agent auto-acknowledge | 1 | 3 | Shipped | Viewing a completed agent tab acknowledges that completion epoch and clears attention until the next run |

---

## Usage & Analytics

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Agent quota status bar | 3 | 4 | Shipped | Bottom status bar with local/remote quota usage for Claude Code and CCS profiles, Codex, Cursor, Devin, OpenCode, Kimi, Grok Build, Antigravity, MiniMax, Mistral Vibe, and Z.ai |
| Per-agent usage charts | 3 | 4 | Partial | Daily token chart for 7, 30, or 90 days from local transcripts of Claude Code, Codex, and Grok Build; other agents are not covered |
| Cost tracking | 3 | 4 | Partial | API-equivalent cost per model for Claude Code, Codex, and Grok Build; other agents are not covered |
| Share/export usage | 2 | 2 | Planned | Export or share usage stats |

---

## Resource & System Management

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Resource manage | 3 | 3 | Shipped | Status-bar Resource Manager: per-session CPU/memory attributed to Project -> Workspace -> Tab, orphan session detection and kill, host memory and load; local host only |
| Space analyzer | 2 | 3 | Planned | Disk space tracking and compaction per workspace |
| Port scanning & dev server management | 3 | 4 | Planned | Auto-detect open ports, panel listing active dev servers |

---

## Remote & Mobile

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| SSH | 5 | 4 | Partial | SSH targets, signed remote runtime bootstrap, Settings → Remote Hosts, `alera ssh-target`, and host-aware workspace metadata; full remote PTY/filesystem/git worktrees as local are not complete |
| Android companion | 5 | 3 | Shipped | Published APK with pairing, terminals, workspaces, files, source control, automations, Bots, and Group Chat. [Android companion](mobile/readme.md) |
| iOS parity with Android | 5 | 3 | Partial | An iOS source target exists. The fork publishes Android APKs and has no published iOS build. [Mobile releases](mobile/readme.md#android-releases) |

---

## CLI

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Alera CLI | 4 | 4 | Shipped | Rust `alera` sidecar: `runtime`, `project`, `workspace`, `tag`, `tab`, `terminal`, `ssh-target`, `mobile`, `orchestration`, and `automation` |

---

## Settings & Customization

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Customizable keyboard shortcuts | 3 | 4 | Shipped | Settings pane to remap chords with conflict detection and reset; no separate file import/export yet |
| Skills system | 3 | 3 | Partial | Install/update the Alera CLI, orchestration, and agent-profiles skills from Settings; no general browse/manage agent skills marketplace |
| MCP configuration management | 3 | 3 | Planned | Manage Model Context Protocol server configurations |
| Project configuration file (alera.toml) | 3 | 4 | Shipped | Per-repo `alera.toml` (and Settings UI overrides) for worktree copy/setup and git hosting provider; sparse checkout presets not in v1 |

---

## Onboarding & Discovery

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Onboarding wizard | 3 | 4 | Planned | Multi-step first-run setup for agents, repos, theme, integrations |
| Feature tips & discovery | 2 | 3 | Planned | Contextual hints for undiscovered features |

---

## Voice

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Voice / dictation / STT | 4 | 2 | Shipped | Dictation on desktop and mobile with local Whisper, a Codex subscription, or an OpenAI-compatible API |

---

## Telemetry & Diagnostics

| Feature | Difficulty | Utility | Status | Notes |
|---|:---:|:---:|:---:|---|
| Telemetry & analytics | 3 | 3 | Planned | Usage analytics with consent management |
| Crash reporting | 2 | 3 | Shipped | Opt-in Sentry reporting for desktop, mobile, and runtime; disabled by default and controlled from diagnostics settings |
| Diagnostic bundles | 2 | 2 | Shipped | Export app and runtime logs plus version metadata as a redacted ZIP; mobile exports logs through the share sheet |
| Privacy settings | 2 | 3 | Partial | Crash-reporting consent exists; general telemetry opt-in/out controls remain to be implemented |
