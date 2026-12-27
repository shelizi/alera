# Alera Roadmap

Comprehensive feature roadmap for Alera. Each feature is scored on two axes:

- **Difficulty** (1–5): estimated implementation effort (1 = trivial, 5 = very complex)
- **Utility** (1–5): how useful or frequently used the feature is in an app of this type (1 = niche, 5 = essential)

### Status legend

| Status | Meaning |
|---|---|
| **Shipped** | Core behavior is implemented and usable |
| **Partial** | Meaningful foundation exists, but the roadmap description is not fully met |
| **Planned** | Not meaningfully implemented yet |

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
| Terminal session persistence | 4 | 4 | Shipped | Runtime host checkpoints, bounded scrollback restore, PTY detach across app restart; live processes survive host lifecycle |
| Terminal quick commands | 2 | 3 | Planned | Shortcut palette for frequently used terminal commands (mobile Terminal Quick Keys are local accessories, not this feature) |
| Floating terminal panel | 3 | 3 | Planned | Floating, resizable terminal overlay with window controls |
| Terminal ligatures | 2 | 2 | Planned | Font ligature support in terminal rendering |
| Ghostty settings import | 2 | 2 | Planned | Import terminal settings from Ghostty config files |
| Terminal stream protocol | 4 | 3 | Shipped | Mobile companion streams terminal I/O over the runtime WebSocket gateway; desktop uses the host socket protocol |
| Tab cycling & reopen closed tab | 2 | 4 | Partial | Next/previous tab and go-to-tab 1–9 shortcuts ship; general workspace-tab reopen remains |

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
| Diff annotations & inline comments | 4 | 3 | Planned | Comment threads on diff lines with popovers |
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
| Kanban panel | 3 | 3 | Planned | Kanban board with status lanes, cards, drag-drop |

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
| Notification system | 3 | 4 | Partial | Native desktop notifications plus opt-in FCM mobile push for attention, done, orchestration, and terminal-exit events with tap routing; desktop tray icon and dock/taskbar badge for pending-review agents ship |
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
| Mobile App | 5 | 3 | Shipped | Pairing, terminals, sidebar parity, multi-account enrollment, push notifications, settings/hooks/quotas, workspace actions, files, source control, automations, Bots, and the group chat; richer non-terminal tab surfaces planned |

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

---

## Score Summary

### Top features by Utility (5/5)

| Feature | Difficulty | Status |
|---|:---:|:---:|
| Agent auto-detection & registry | 3 | Partial |
| Agent status tracking | 3 | Shipped |
| Terminal search | 2 | Shipped |
| File Explorer panel | 4 | Shipped |
| Code edition with LSP support | 5 | Partial |
| Search panel | 3 | Shipped |
| Diff panel | 4 | Shipped |
| Diffs per file | 3 | Shipped |
| Git status with operations | 4 | Shipped |
| Orchestration between agents | 5 | Shipped |
| Quick Open / Command Palette | 3 | Shipped |
| Activity feed | 3 | Shipped |

### Lowest difficulty with high utility (Difficulty ≤ 2, Utility ≥ 4)

| Feature | Difficulty | Utility | Status |
|---|:---:|:---:|:---:|
| Terminal search | 2 | 5 | Shipped |
| Open in with other softwares | 2 | 4 | Partial |
| Tab cycling & reopen closed tab | 2 | 4 | Partial |
| Autosave | 2 | 4 | Shipped |
| Worktree navigation history | 2 | 4 | Shipped |
| Status bar | 2 | 4 | Partial |

### Recently reconciled from code audit (2026-12-27)

Features whose status or scope was checked against the current implementation:

| Feature | Current status |
|---|:---:|
| Terminal session persistence | Shipped |
| Terminal stream protocol | Shipped |
| Image diff | Shipped |
| Worktree sleep/wake | Shipped |
| Alera CLI | Shipped |
| Customizable keyboard shortcuts | Shipped |
| Project configuration file | Shipped |
| Agent auto-acknowledge | Shipped |
| Code edition (without LSP) | Partial |
| SSH targets/bootstrap | Partial |
| Notification system | Partial |
| Skills install controls | Partial |
| Worktree metadata (rename/tags/pins) | Partial |
| Tab cycling (general reopen pending) | Partial |
| Open in file manager / browser / Zed / VS Code | Partial |
| External file watch foundation | Partial |
| Activity feed | Shipped |
| Status bar (quota and Resource Manager) | Partial |
| Agent registry (fixed set) | Partial |
| Agent interrupt detection | Partial |
| Managed agent profiles and trust controls | Shipped |
| Prompt-driven workspace creation | Shipped |
| Crash reporting | Shipped |
| Diagnostic bundles | Shipped |
| Privacy settings | Partial |
| Automations system | Shipped |
| Quick Open / Command Palette | Shipped |
| Conflict view and resolver | Shipped |
| Conflict resolution with AI | Shipped |
| Worktree manual ordering | Shipped |
| Voice / dictation / STT | Shipped |
| Per-agent usage charts and cost tracking | Partial |
| Smart workspace naming | Partial |
| Editor scroll restore | Partial |

### Available but not part of the scored plan

These exist in the current code and were never scored here:

| Feature | Current state |
|---|---|
| Bots and group chat | Available on desktop, mobile, and the web prototype |
| Reading Diff and AI Code Review | Available on desktop, and on mobile for committed changes |
| Text Actions | Available on desktop |
| Configuration Sync | Available on desktop and mobile |
| Self-hosted private server | Available |
| Browser client (`web_app/`) | Prototype, for the private server only |
| Alera Native (`desktop_gpui/`) | Experimental, no public release |
