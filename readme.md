<h1 align="center">
  <img src="assets/logo/alera-logo.png" alt="Alera" width="64" valign="middle" /> Alera
</h1>

<p align="center">
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-blue?style=for-the-badge" alt="Supported platforms" />
  <img src="https://img.shields.io/badge/Built%20with-Flutter%20%2B%20Rust-3DDC84?style=for-the-badge&logo=flutter&logoColor=white" alt="Built with Flutter and Rust" />
  <img src="https://img.shields.io/badge/Engine-Ghostty%20VTE-111111?style=for-the-badge" alt="Ghostty VTE engine" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue?style=for-the-badge" alt="License" /></a>
</p>

<p align="center">
  <strong>The native, performance-first agentic development environment.</strong><br/>
  Run Claude Code, Codex, Grok Build, Amp, Antigravity, OpenCode, Copilot, Cursor, Devin, fx, Mistral Vibe or any other CLI agent side-by-side, each in its own Git worktree, all tracked in one place.<br/>
  Built with <strong>Flutter + Rust + Ghostty</strong>. No Electron. No bundled Chromium. Runs on <strong>macOS, Windows, and Linux</strong>.
</p>

<p align="center">
  <a href="#install"><strong>Get Alera →</strong></a> &nbsp;·&nbsp;
  <a href="https://github.com/shelizi/alera/releases"><strong>Releases</strong></a> &nbsp;·&nbsp;
  <a href="docs/"><strong>Docs</strong></a> &nbsp;·&nbsp;
  <a href="roadmap.md"><strong>Roadmap</strong></a>
</p>

<p align="center">
  A fork of <a href="https://github.com/leynier/alera">leynier/alera</a>, the original project by Leynier Gutiérrez González.
</p>

<p align="center">
  <img src="assets/product/desktop-agents.webp" alt="Alera split panes with a Claude agent waiting for approval beside a terminal" width="920" />
</p>

<p align="center">
  <img src="assets/product/desktop-agents.webp" alt="Alera split panes with a Claude agent waiting for approval beside a terminal" width="32%" />
  &nbsp;
  <img src="assets/product/desktop-new-workspace.webp" alt="Alera new workspace dialog starting a Claude agent from a prompt" width="32%" />
  &nbsp;
  <img src="assets/product/mobile-pair.webp" alt="Alera mobile companion workspaces and agent waiting for input" width="32%" />
</p>

---

## Why Alera

Agentic coding is the new bottleneck of developer tooling. Most "AI IDEs" today wrap a single chat backend inside an Electron shell: slow to start, heavy on RAM, locked to one provider, and limited to one task at a time.

Alera takes the opposite bet:

- **Bring your own agent.** Alera is terminal-first. Every CLI coding agent runs in its own real PTY, the way it was meant to. Bots and the group chat are an optional layer that uses the agents you already installed and signed in to, so there is no vendor lock-in
- **Run many agents at once.** Each task gets its own Git worktree, its own tabs, and its own terminals, so Claude, Codex, Amp, and friends can work in parallel without stepping on each other
- **Native performance.** Flutter for a fast, consistent desktop UI. Rust for the PTY and process layer (`portable_pty`). Ghostty's VTE engine for terminal parsing. No Electron, no embedded browser, no JS event loop in the hot path
- **See what your agents are doing.** Lifecycle hooks for the most popular CLI agents stream their activity into Alera so you can tell, at a glance, which terminals are idle, working, or waiting on you
- **Hand out work from one chat.** Bots keep their own purpose, memory, and schedules, and a group chat across all projects lets a lead start workers, follow the agents you opened yourself, and bring back their questions and reports
- **Take attention with you.** Optional Alera accounts and Firebase push can notify a subscribed phone when an agent waits, blocks, or reaches an orchestration decision, even after the desktop UI closes
- **Track agent quotas.** A bottom status bar shows local or remote quota usage for Claude Code and CCS profiles, Codex, Cursor, Devin, OpenCode, Kimi, Grok Build, Antigravity, MiniMax, Mistral Vibe, and Z.ai
- **Edit code with language intelligence.** A built-in editor with go to definition, implementations, and references for C#, Dart, Go, PHP, Python, Rust, TypeScript, and JavaScript, plus one-click handoff to Zed or VS Code
- **See what they cost.** A Resource Manager in the status bar attributes live CPU and memory to each project, workspace, and terminal tab, so you can tell which agent is eating the machine
- **Never lose a terminal again.** Terminals belong to a background runtime host, not to the window. Close the app and your processes keep running; come back, even after a reboot, and your tabs, layout, and scrollback are still there

---

## Supported CLI agents

Alera works with **any CLI agent**. The agents below ship with first-class integration today (icons, managed lifecycle hooks, and live activity tracking):

<p>
  <a href="https://docs.anthropic.com/claude/docs/claude-code"><kbd><img src="assets/agents/claude.svg" width="16" valign="middle" /> Claude Code</kbd></a> &nbsp;
  <a href="https://github.com/openai/codex"><kbd><img src="assets/agents/codex.svg" width="16" valign="middle" /> Codex</kbd></a> &nbsp;
  <a href="https://ampcode.com/manual#install"><kbd><img src="assets/agents/amp.png" width="16" valign="middle" /> Amp</kbd></a> &nbsp;
  <a href="https://antigravity.google/docs/cli-overview"><kbd><img src="assets/agents/agy.png" width="16" valign="middle" /> Antigravity (Agy)</kbd></a> &nbsp;
  <a href="https://opencode.ai/docs/cli/"><kbd><img src="assets/agents/opencode.png" width="16" valign="middle" /> OpenCode</kbd></a> &nbsp;
  <a href="https://cursor.com/cli"><kbd><img src="assets/agents/cursor.png" width="16" valign="middle" /> Cursor</kbd></a> &nbsp;
  <a href="https://docs.github.com/en/copilot/how-tos/set-up/install-copilot-cli"><kbd><img src="assets/agents/copilot.svg" width="16" valign="middle" /> GitHub Copilot</kbd></a> &nbsp;
  <a href="https://pi.dev"><kbd><img src="assets/agents/pi.svg" width="16" valign="middle" /> Pi</kbd></a> &nbsp;
  <a href="https://x.ai/cli"><kbd><img src="assets/agents/grok.png" width="16" valign="middle" /> Grok Build</kbd></a> &nbsp;
  <a href="https://devin.ai"><kbd><img src="assets/agents/devin.svg" width="16" valign="middle" /> Devin</kbd></a> &nbsp;
  <a href="https://fx.sh"><kbd><img src="assets/agents/fx.svg" width="16" valign="middle" /> fx</kbd></a> &nbsp;
  <a href="https://docs.mistral.ai/vibe/code/cli"><kbd><img src="assets/agents/vibe.svg" width="16" valign="middle" /> Mistral Vibe</kbd></a>
</p>

OpenCode v1 and OpenCode 2 are separate agent types that can run side by side. Anything else that runs in a terminal (Gemini CLI, Goose, Kimi, Crush, Continue, Aider, your own scripts) works out of the box. Activity tracking is incrementally rolling out per agent.

---

## What you get today

Alera is in active development. These are the features shipping **right now**:

### 🗂️ Project & workspace registry

Register existing local folders or clone Git repositories from one place. Git-backed projects can spin up multiple **workspaces** backed by real Git worktrees: create a branch from a source branch or reuse an existing local branch, one task or experiment per workspace, fully isolated.

### 🌳 Worktree-native workflow

Group workspaces by project, keep a flat list, or organize them into custom **Sections** across projects. Desktop and mobile share section assignments and view preferences; unassigned workspaces appear under **Others**. See [Workspace Sections](docs/workspace-storage.md#workspace-sections).

Every workspace is a worktree. Less branch juggling, fewer "wait, what was I working on?" moments. Switching contexts is instant, and your agents never collide on the same files.

Worktrees created outside Alera (from the Git CLI or another tool) are detected and imported as workspaces automatically, and branch or path changes stay in sync. The open workspace and any workspace with a terminal stay in the expanded list. Other workspaces fold into a per-project **Not Active** section, and workspaces with no open tabs, no running agent, and no activity for 30 days (configurable, or off) move into a per-project **Archived** section. Pinned and default workspaces are never archived.

Prompt-driven creation starts an agent in a new workspace straight from a task description. A project can copy files and run setup commands in every new worktree, which happens in a visible **Setup** tab.

### 🤖 Multi-agent terminals

Open multiple terminals per workspace, organised in tabs. Run Claude Code in one, Codex in another, Amp in a third, all in parallel and all visible at the same time. Each terminal is a full PTY backed by Rust (`portable_pty`) and parsed by Ghostty's VTE. The new-tab menu lists the agent CLIs detected on your machine, and sidebar rows and project headers show per-state agent counts. **Agent Profiles** save a model, permission mode, and other launch options for an agent. On Windows, a tab can be moved to a window of its own.

### 📡 Live agent activity tracking

Managed lifecycle hooks for Claude, Codex, Grok Build, Amp, OpenCode, Antigravity, Cursor, Copilot, Pi, Devin, fx and Mistral Vibe stream agent events into Alera. You can see which agents are **idle, working, or waiting on input** without staring at every terminal.

**Global Agents** lists every agent of all projects in one place, whoever started it: the ones that need you first, then the ones still working, then finished turns. Unread results are kept by the runtime host, so a turn that finished while no app was open still shows up, and reading it in one window marks it as read on your other desktops and paired phones. The same page and the group chat board support multi-select filtering by agent type, can switch between list and board views, and can search earlier Claude Code and Codex conversations once you turn on local indexing, and resume one in a new tab.

### 💬 Bots & group chat

A **Bot** is a persistent assistant with its own name, purpose, agent, chats, and memory. It lives above the projects in the sidebar, opens as a tab, and starts and stops its agent by itself. Claude Code and Codex connect directly through the installed program when it is recent enough; Antigravity, Devin, Grok Build, and Mistral Vibe connect through the Agent Client Protocol. Chats show thoughts, tool calls, and changed files, accept attachments, can be searched and forked, and can continue with another agent. Schedules let a Bot work on its own while the runtime host is running.

The **Group Chat** is one chat for all projects, with a project filter for reading:

- Write to a Bot or worker with `@`, choose a project with `#`, or address nobody and let the **Lead** answer. One message can address multiple Bots, and you can search group chat messages (with a fuzzy-search toggle). The agent, model, and effort of the lead can be changed below the message
- Start workers from saved Agent Profiles or directly from the installed agent CLIs. Their questions and reports come back to the chat, and names link to their terminals. You can also switch a running Agent's model and effort from supported terminal tab menus
- Answer questions by choosing from buttons or in your own words, and ask the lead to check a report or delegate work to another Bot
- Ask the lead to follow an agent you started yourself (or add another running agent to the chat), and it hears when that agent finishes, needs an answer, or fails
- Keep an ordered **Lead Todo List** on the host (separate from an agent's in-memory plan), with short single-line titles (up to 80 characters), optional expandable details (up to 500 characters), and up to 100 items, alongside countdown and scheduled reminders delivered to the group chat
- Configure **Dispatch Order**, **Lead Agent Order** (automatic failover when the lead's quota is exhausted), worker limits, report format, and unchecked-report reminder intervals. Detected model menus are available in dispatch order rows
- Track related branches with host-persisted **Merge Batches**: the lead can record verification, review, and test checks per branch tip and only merge through the batch gate once required checks pass for the current commit (it never pushes or releases)
- Dispatch user tasks (and, when both hosts support `peerFilesV1`, attachments at 25 MiB per file and 1 GiB per source; a group chat message allows up to 10 attachments, while the cross-host protocol allows up to 20) to another approved computer of the same account via a self-hosted server after comparing a six-digit verification code in **Settings → Other Computers**. Relay traffic shares one connection per host pair and completed attachments are retained for 7 days after the assignment ends; lead dispatch and follow-up messages to running remote tasks are not implemented yet. See [Work From Other Computers](docs/peer-access.md)
- Give work to an Agent that runs elsewhere, through the remote MCP endpoint of a self-hosted server. Off until you share a project and confirm the connection. See [External Agents](docs/external-agents.md)
- A report is not treated as success: you or the Bot accept it separately

The runtime host stores the messages and does the dispatching, so the work goes on with the app closed. Every turn uses the plan of the agent behind it. Claude Code and Codex are recommended as lead; other agents are not fully tested in that role. See [Bots](docs/classic-bots-v1.md).

### ⏰ Automations

Run a prompt once or on a cron schedule, in an existing tab, a fresh tab, or a new managed workspace. Automations need approval of the exact revision before they run, and offer an optional precheck command, retries, overlap rules, and a run history. The runtime host runs them, so no window has to be open.

### 📊 Agent quota tracking

A bottom status bar keeps provider quota usage in sight while agents run: Claude Code and CCS profiles, Codex, Cursor, Devin, OpenCode, Kimi, Grok Build, Antigravity, MiniMax, Mistral Vibe, and Z.ai, resolved locally or remotely. Hover for the detailed breakdown, and know before an agent stalls that you're about to hit a limit.

The group chat lead can read current quota windows through `alera.list_agent_quotas`, with per-window estimated remaining usable duration (calculated as an estimate once readings are at least a minute apart) and remaining-quota threshold reminders (`75%`, `50%`, `25%`, and `10%`). See [Agent Quotas](docs/agent-quotas.md).

**Agent usage** adds up the tokens and API-equivalent cost of Claude Code, Codex, and Grok Build from their local transcripts for the last 7, 30, or 90 days, by day and model.

### 🧮 Resource Manager

A status-bar chip opens a panel that attributes live CPU and memory to **Project → Workspace → Terminal tab**, with memory sparklines, Alera's own app and sidecar rows, and machine memory and load for context. Terminal sessions the host still holds but no tab claims are listed as orphans and can be killed in one click. Sampling runs in the Rust sidecar and only while something is watching.

### 🕸️ Inter-agent orchestration

Agents coordinate through orchestration protocol v2: workspace-scoped coordinator runs, atomic spawn/readiness/acceptance, durable task ownership, context-aware completion and cancellation, runtime liveness leases, structured results, decision gates, and persistent messaging. A workspace has at most one active coordinator while unrelated workspaces can run concurrently. A coordinator can propose an execution plan that you approve or reject before it dispatches anything. See [Orchestration](docs/orchestration.md).

An opt-in Alera MCP server lets managed Claude Code and Codex profiles list projects and workspaces, select tabs, open files, and create workspaces. It is an alpha and has been verified mainly on Windows.

### 💾 Persistent terminal sessions

Close Alera and reopen it: your terminals, their scrollback, their layouts, and the processes you launched are still there, because the runtime host owns them. Long-running agent runs survive an app restart instead of vanishing with the window.

A reboot or a stopped host ends the processes, but tabs, layouts, and saved scrollback come back. When Alera could verify the original conversation, a local agent tab reopens that conversation instead of an empty agent.

### 🎨 Terminal customization

Per-terminal configuration: font, size, theme, behaviour, and output refresh rate (5-120 fps). Built on top of the same engine that powers Ghostty for predictable, high-fidelity rendering. On Windows, PowerShell 7 is detected from standard install locations, Scoop, and `PATH`, with a custom path override. The **Terminal Composer** offers a multi-line field for longer prompts, and terminals can be searched with `Mod+F`. Alera asks before closing a tab that still has running processes or agents, and any terminal tab can be reopened in a native terminal (Windows Terminal or Git Bash, Terminal.app, or `x-terminal-emulator`).

### 🎙️ AI dictation

Dictate into terminals, workspace prompts, Source Control, and pull request fields. Desktop can transcribe locally with checksum-verified Whisper models, through the experimental realtime API included with a Codex subscription, or through an OpenAI-compatible audio transcription API with a custom model and base URL. API tokens use the system credential store with a private mode-`0600` file fallback when the Linux keyring is unavailable, and Settings includes an integrated recording test. Mobile can use on-device Whisper, offline system recognition, call an OpenAI-compatible API directly with a token stored securely on the phone, or send reviewed audio to the paired runtime for Whisper, Codex subscription, or OpenAI-compatible transcription. Recordings can be reviewed before transcription, and completed transcripts can optionally be cleaned up or summarized through the selected AI Assist subscription.

### 📝 Code editor & language intelligence

Open and edit files in workspace tabs, with syntax highlighting for more than a hundred file types, in-file find and replace, comment toggling (`Mod+/`), optional autosave, and text encoding selection (UTF-8, UTF-16, Big5, GBK, Shift-JIS, EUC-JP, EUC-KR, Windows-1252, and more). Files changed on disk reload automatically when there are no unsaved edits, and `F5` reloads a document on demand.

Language intelligence is opt-in per language and covers C#, Dart, Go, PHP, Python, Rust, TypeScript, and JavaScript. Tree-sitter parsing supplies symbols and folding, and a language server adds go to definition, `Mod`+click to implementations, and a References panel (`Shift+F12`). Language servers (`csharp-ls`, `gopls`, `pyrefly`, `ty`, `pyright`, `rust-analyzer`, `intelephense`, `typescript-language-server`) can be installed automatically at pinned, checksum-verified versions, and the status bar shows indexing progress with a Reindex action.

**Text Actions** are reusable AI instructions that rewrite the selected text in Alera's text fields, with the agent and model you choose.

### 🧭 External editors

Prefer your own editor? Workspaces, explorer items, changed files, and pull request comment locations can open in **Zed** (default) or **VS Code**, jumping to the exact line. Set the default code-open target to Alera or the external editor, choose new-window or reuse-window mode, and optionally open every new workspace in the external editor automatically.

### 🗃️ File explorer, search & previews

Browse workspace folders in a tree-based explorer with a file filter, a git-ignored toggle, a Windows hidden-items toggle, and inline rename. On Windows, copy and cut share the file clipboard with File Explorer. Quick Open can optionally include git-ignored files, and a full path pasted into it opens a file in its default application or a folder in the system file manager. Search and replace across the workspace with regex and include/exclude patterns. Preview Markdown, PDFs, Mermaid diagrams, and images in dedicated tabs, right next to your terminals. The **Command Palette** finds actions by name.

Use Ctrl+Alt+click on Windows/Linux or Cmd+Option+click on macOS to open a file, search match, Git diff, pull request diff, or supported preview action in another workbench pane. The gesture creates a split when necessary and reuses only tabs in the destination pane. Ordinary clicks and Ctrl/Cmd multi-selection keep their existing behavior.

### 🔀 Visual source control

Review structured diffs side-by-side or unified, with per-file and aggregated views, syntax highlighting, a full-file view, whitespace modes, and an overview ruler. The working-tree side of a side-by-side diff is editable and saves straight to disk. Stage, commit, amend, stash, and discard visually, with AI-powered commit message suggestions. Submodules get lazy read-only status and diff inspection.

When a merge stops on conflicts, a dialog shows them file by file. Accept the current or incoming side, edit the result by hand, or review an AI suggestion before applying it. A **Reading Diff** condenses a large diff into a short overview, and **AI Code Review** lists findings with suggested fixes for committed changes. Both need an AI Assist agent, and review findings still need a human check.

The commit graph opens as a main-area tab that walks all branches or a single branch perspective. Choose **View File History** from an Explorer file or file tab context menu to open a separate graph of that file's commits across all branches. The file graph keeps branch connections through skipped commits. Context menus on commits and refs cover checkout, cherry-pick, revert, reset (soft, mixed, hard), merge, rebase, tags, branch management, pull and push, and creating a new linked worktree from any commit or branch.

### ✅ Pull requests & checks

Work with pull requests and merge requests per worktree on GitHub, GitHub Enterprise Server, GitLab, and Azure DevOps without leaving Alera: create, edit, comment (with Markdown), toggle draft status, and merge. GitHub repositories can also discover native pull request stacks, build a stack directly from ordered workspaces while reusing or creating their pull requests, extend a stack from existing pull requests, and merge atomically through the current layer. CI checks are grouped by status with drill-down into check details. Review titles and descriptions can be AI-generated from the branch changes, and the workspace menu opens the repository in your browser in one click. Self-hosted GitHub and GitLab instances are selected explicitly in project settings; Alera uses the hostname from the repository remote with the official `gh` or `glab` CLI.

### 🖥️ Truly native, truly cross-platform

One codebase, three real desktops. Native window chrome, native keyboard shortcuts (⌘ on macOS, Ctrl elsewhere), dark-mode-first UI built on the Alera design system. No Electron, no embedded browser, no 400 MB install.

### 🌐 Localized interface

The app is available in English, Traditional Chinese, Simplified Chinese, and Japanese, following the system language by default or chosen explicitly in Settings.

### 🔄 Built-in updates

The published Windows and macOS builds can update themselves from this repository's releases. Each update is verified through an Ed25519 signature and a SHA-256 checksum before it is installed, and nothing is installed until you choose **Install Update**. Automatic checks are off by default. See [Updating](#updating).

### 📱 Mobile companion

A separate Flutter app lives under `mobile/` for Android and iOS. Pairing starts from **Settings → Mobile Devices** in the desktop app or through `alera mobile ...`. The mobile app stores device tokens in platform secure storage and connects directly to the runtime-host mobile WebSocket gateway over your LAN, Tailscale, NetBird, or your own TLS endpoint, so the desktop app does not need to stay open. **Remote Access** is an opt-in fallback through an end-to-end encrypted relay for when no direct path works. Its workspace surface mirrors the desktop sidebar with shared grouping, sorting, filtering, tags, collapse state, pins, workspace activity, direct-workspace agent presence, terminal indicators, and managed-workspace actions. Mobile can also browse the host filesystem, manage projects, rename every workspace tab, configure runtime-portable settings and agent hooks, inspect and configure agent quotas, register the host CLI, and install the Alera agent skills without a desktop process.

Beyond terminals, the phone browses, searches, previews, and edits workspace files, stages and commits changes, shows diffs and the commit graph, switches supported Agents' model and effort from the terminal tab menu, filters Agents and the group chat board by Agent type, searches group chat messages, and manages automations. It shares the agent list and its read state with the desktop, and its account device list shows device names, last connected IPs, and added/last-connected timestamps. Bots and the group chat are available once **Paired mobile management access** is allowed in the desktop's Management Agent settings; it is off by default. See the [mobile readme](mobile/readme.md) for the full surface.

Agent summaries expand locally per paired host, expose runtime-owned details, open the exact terminal tab, and confirm before closing it. Terminal Quick Keys are phone preferences and can be shared manually through Configuration Sync.

**Settings → Configuration Sync** shares portable preferences, agent profiles and prompts through your Alera account. Review differences, choose local or remote values, apply to a selected device, upload a new revision, or compare an earlier revision. Desktop and mobile preserve each other's configuration blocks. Credentials, local paths and consent records stay on the device. With a self-hosted server the desktop also reviews and shares the lead and the group chat settings. See [Configuration Sync](docs/configuration-sync.md) for scope, recovery and storage details.

Optional Alera accounts use Google or GitHub sign-in on the desktop. A paired runtime delegates a separate mobile session without asking the phone to repeat provider sign-in. A phone can retain multiple Alera account sessions and subscribe independently to multiple runtimes. After explicit opt-in, the runtime can send Firebase notifications for attention events while the app is closed, with agent-finished and terminal-exit categories available but off by default. Notification payloads can name the project and workspace, but never contain prompts, terminal input or output, source code, or repository contents. The implementation requires production OAuth, cloud, and Firebase configuration before a release can exercise it end to end; Android is the first verification target, while iOS additionally requires Apple signing and APNs configuration.

### 🌍 Web client & self-hosted server (prototype)

`web_app/` is a browser client for a self-hosted Alera server. Sign in, pick one of your hosts, and work in a desktop-style layout: projects and workspaces, up to four split panes, terminals and agents, files, source control with the commit graph, automations, Bots, and the group chat. It can be installed from the browser as its own window. Each new browser has to be approved in the desktop app, and traffic to the host is end-to-end encrypted through the relay. It works only with the private server, not with the hosted cloud. See the [web client readme](web_app/readme.md) for its limits.

The private server runs as a single instance with Docker Compose, uses SQLite by default or PostgreSQL, and supports local password accounts without Google, GitHub, Cloudflare, or Firebase. Keep it behind a VPN or an IP allowlist. See the [private deployment guide](cloud/deploy/private/README.md).

### 🧪 Alera Native (experimental)

`desktop_gpui/` holds a second desktop frontend written in Rust with GPUI. It runs beside the Flutter app and shares its runtime host, so projects, terminals, shared scratch tabs, Bots, and the group chat are the same in both. It also includes **Other Computers** settings, cross-host group-chat dispatch, and expandable lead todo details. It has no public release or automatic updates and is developed and tested mainly on Windows; cross-platform and full real-device verification are still pending. Build it from source with `cargo run --manifest-path desktop_gpui/Cargo.toml -- <path-to-a-project>`; see its [readme](desktop_gpui/README.md).

### 🛰️ Standalone runtime & remote hosts

The standalone runtime can be kept alive on a workstation or VPS with `alera runtime start`, inspected with `alera runtime status`, and stopped with `alera runtime stop`. A non-forced stop refuses to close while sessions or runtime jobs are active. Agent status integrations, automatic agent terminal spawning, and coordinator workers are runtime-owned; use `alera runtime agents status`, `enable`, or `disable` to manage integrations without launching desktop Flutter.

**Settings → Remote Hosts** and `alera ssh-target` register SSH machines and install a verified runtime on them. Using remote worktrees and terminals as if they were local is not finished yet. See [Remote Host Bootstrap](docs/remote-host-bootstrap.md).

---

## What's next

Alera is shipping fast. A non-exhaustive list of what's on the roadmap:

- **SSH worktrees**: run agents on remote machines as if they were local
- **Mobile tab surfaces**: show the desktop's non-terminal tabs in the mobile app
- **Richer language intelligence**: completion, hover, rename, and diagnostics on top of today's navigation features
- **More forge & tracker integrations**: Additional git forges, Linear, and issue-tracker linking per worktree
- **MCP management, skills, and more**

See the full [roadmap](roadmap.md) for the complete picture, including difficulty/utility scoring per feature.

---

## Install

Prebuilt versions are published on [GitHub Releases](https://github.com/shelizi/alera/releases):

| Platform | File | Where |
|---|---|---|
| Windows x64 | `alera-<version>-windows-x64.zip` | [Latest desktop release](https://github.com/shelizi/alera/releases/latest) |
| macOS 14 or newer, Apple Silicon | `alera-<version>-macos-arm64.zip` or `.tar.gz` | [Latest desktop release](https://github.com/shelizi/alera/releases/latest) |
| Android | `alera-<version>-android.apk` | Newest release whose tag ends in `-mobile` in [all releases](https://github.com/shelizi/alera/releases) |

There is no prebuilt version for Linux, Intel Macs, Windows on ARM, or iOS. On Linux, [run Alera from source](#run-from-source). Every download has a `.sha256` file next to it for checking its integrity.

### Windows

Extract the whole ZIP into a folder you can write to, such as one inside your user folder, and start `Alera.exe`. Keep the files together, because the app needs the ones beside it. The build has no Authenticode signature, so SmartScreen may warn about an unknown publisher the first time.

### macOS

Extract the archive and move `Alera.app` to `/Applications`. The build is not notarized, so macOS blocks the first start. Allow it under **System Settings → Privacy & Security**, or remove the quarantine attribute after you have checked the download:

```bash
xattr -dr com.apple.quarantine /Applications/Alera.app
```

### Android

Download the APK on the phone and open it. Android asks once for permission to install apps from that source. Then pair the phone from **Settings → Mobile Devices** in the desktop app.

### Updating

- **Windows and macOS**: use **Check for Updates** in **Settings → Updates**, then **Install Update**. Turn on **Automatically check for updates** to have Alera look for a new version when its window becomes visible and every 15 minutes while it stays visible. You can also replace the app by hand with a newer download.
- **Android**: the app looks for a newer APK once per launch and offers it. It never installs anything by itself.
- **From source**: pull the changes and build again. Development builds do not update themselves.

### Run from source

Alera is a Flutter desktop app. Use Flutter 3.47.2 or newer with Dart 3.13.2 or newer; CI is pinned to Flutter 3.47.2. You also need a working Rust toolchain (`rustup`), [Zig](https://ziglang.org/download/) 0.16.0, Git, and the native compiler toolchain for your desktop platform. The Rust workspace under `rust/` provides both the native terminal-host sidecar (`alera-cli`) and the git layer (`alera_native`, compiled into the app through `flutter_rust_bridge`). Zig builds the vendored `ghostty_vte` terminal engine, which a checkout like this one compiles from its own submodule rather than downloading.

Linux source builds also require system development packages. Install the [Ubuntu and Debian prerequisites](.github/CONTRIBUTING.md#local-setup) before running the app.

```bash
git clone https://github.com/shelizi/alera.git
cd alera
make init-submodules
flutter pub get

# Pick your platform:
flutter run -d macos
flutter run -d windows
flutter run -d linux
```

#### Windows source setup

Install Visual Studio 2022 with the **Desktop development with C++** workload and a Windows 10 or 11 SDK, Flutter 3.47.2 or newer, Git for Windows, and Rustup. PowerShell 7 is recommended for the repository debug flows. Then run the idempotent setup from a normal PowerShell terminal; it also pins native builds to the supported Visual Studio 2022 CMake generator:

```powershell
pwsh -File tool/development/setup_windows.ps1 -InstallMissingTools
flutter run -d windows
```

The setup verifies the Flutter/Dart versions and Visual Studio workload, enables Git long paths, installs Zig 0.16.0 and LLVM through Scoop or WinGet when requested, persists the CMake and Bindgen environment needed by native Windows dependencies, repairs the required nested submodules, resolves packages, and runs the native-asset preflight. It does not initialize the large optional projects under `reference_projects/`; use `make init-reference-submodules` only when you need those sources. The first Ghostty build can spend several minutes compiling without output, while later builds reuse the native-asset cache.

To diagnose an existing machine without changing it, use:

```powershell
pwsh -File tool/development/setup_windows.ps1 -CheckOnly
```

If `flutter pub get` reports an unsupported Flutter or Dart SDK, switch the checkout to Flutter 3.47.2 or newer instead of changing Alera's locked dependencies.

By default a local build runs as **Alera Dev** (`dev.leynier.alera.dev`) so it can coexist with an installed release without sharing user data. Set `ALERA_FLAVOR=release` to opt back into the release identifier.

Regenerate the `flutter_rust_bridge` bindings after changing the Rust API (`rust/src/api`) with `make frb-generate`.

---

## Performance & architecture

Alera is built around three deliberate engineering choices:

```diagram
╭──────────────────────────╮    ╭──────────────────────────╮    ╭──────────────────────────╮
│         Flutter          │    │           Rust           │    │      Ghostty VTE         │
│    Native desktop UI,    │ ─> │   PTY + process layer    │ ─> │    Terminal parser &     │
│   shell, design system   │    │    via portable_pty      │    │  renderer (no Electron)  │
╰──────────────────────────╯    ╰──────────────────────────╯    ╰──────────────────────────╯
```

- **Flutter** for the desktop shell, design system, and UI: fast startup, consistent look across macOS / Windows / Linux, fully native rendering
- **Rust** for the PTY and process boundary through [`portable_pty`](https://crates.io/crates/portable-pty), so spawning, signalling, and resizing real terminals stays predictable on every OS
- **Ghostty's VTE** through `ghostty_vte_flutter` for terminal parsing: the same engine that powers the Ghostty terminal emulator
- **Drift / SQLite** for local persistence of projects, workspaces, tabs, layouts, settings, and terminal state
- **Axum / Postgres** for the optional account and push service (SQLite by default for a self-hosted server), kept outside the local runtime-host protocol
- **No Electron, no Chromium, no Node runtime** in the desktop or mobile apps

For more, see [`docs/architecture.md`](docs/architecture.md).

---

## Inspired by great open source projects

Alera stands on the shoulders of brilliant work in the agentic dev and terminal space. Special thanks to:

- **[Alera](https://github.com/leynier/alera)** by Leynier Gutiérrez González: the original project this repository is forked from
- **[Orca](https://github.com/stablyai/orca)**: the primary inspiration for worktree-oriented, multi-agent product thinking
- **[Ghostty](https://ghostty.org/)**: the bar for fast, high-quality terminal experiences
- **[xterm.js](https://xtermjs.org/)**: ecosystem reference for terminal compatibility
- **[Flutter](https://flutter.dev/)**: the foundation that makes Alera's cross-platform desktop UI possible
- **[Drift](https://drift.simonbinder.eu/)** and **[desktop_updater](https://pub.dev/packages/desktop_updater)**: used for local persistence and desktop update plumbing

---

## Developing

Want to contribute or hack on Alera locally? Start with:

- [`AGENTS.md`](AGENTS.md): contributor and agent governance rules
- [`docs/architecture.md`](docs/architecture.md): architecture glossary and naming rules
- [`docs/fork-classic-updates.md`](docs/fork-classic-updates.md): signed desktop updates of this repository
- [`docs/testing.md`](docs/testing.md): unit, widget, golden, E2E, and coverage workflow
- [`docs/ui-styleguide.md`](docs/ui-styleguide.md): design tokens and UI rules

### Project layout

- `lib/src/app`: bootstrap, dependency providers, theme setup
- `lib/src/shared`: shared infrastructure (process, storage, helpers)
- `lib/src/features/projects`: project registry and project sidebar UI
- `lib/src/features/workbench`: workspaces, tabs, split layouts, terminal runtime
- `lib/src/features/agent_status`: agent lifecycle hooks and activity tracking
- `lib/src/features/management_agent`: Bots and group chat in the desktop app
- `lib/src/features/automations`: scheduled agent work
- `lib/src/features/language_intelligence`: language servers, semantic navigation, and per-language extensions
- `lib/src/features/external_editor`: Zed and VS Code launchers
- `lib/src/features/updater`: update archive parsing and desktop updater integration
- `lib/src/features/shell`: top-level application shell
- `lib/src/design_system`: shared Alera UI components
- `packages`: Dart packages shared by the desktop, mobile, and web apps, including the Bots and group chat interface
- `mobile`: separate Android and iOS companion app
- `web_app`: browser client for a self-hosted server (prototype)
- `desktop_gpui`: experimental native desktop frontend in Rust and GPUI
- `native_preview`: Windows document preview shared by the desktop frontends
- `rust`: native Flutter layer, shared runtime core, and the `alera` runtime-host CLI
- `cloud`: containerized Axum account and push service, and the self-hosted private server
- `edge`: Cloudflare Worker that protects and forwards the public API
- `infra/production`: OpenTofu resources for the production cloud boundary
- `landing`: static Astro website and account trust pages

### Checks

```bash
flutter analyze
flutter test --coverage --exclude-tags golden
dart run tool/quality/coverage_report.dart --input coverage/lcov.info --min-lines 100 --worst 25
```

Use `flutter test --tags golden` for visual regression tests and `flutter test integration_test -d macos` for local desktop E2E smoke coverage. See [`docs/testing.md`](docs/testing.md).

### Desktop flavors

Alera builds in two flavors selected by `ALERA_FLAVOR`:

| Flavor    | Bundle ID                  | Display name | Notes                                            |
|-----------|----------------------------|--------------|--------------------------------------------------|
| `dev`     | `dev.leynier.alera.dev`    | Alera Dev    | Default for local builds. Auto-update disabled.  |
| `release` | `dev.leynier.alera`        | Alera        | Used by CI and public release artifacts.         |

See [`lib/src/core/build_flavor.dart`](lib/src/core/build_flavor.dart) for the canonical strings.

---

## Releases and updates

GitHub Actions builds and publishes the releases of this repository. A desktop release gets a `vX.Y.Z` tag and an Android release a `vX.Y.Z-mobile` tag, with separate version numbers.

- [GitHub Releases](https://github.com/shelizi/alera/releases) hold every download and its SHA-256 checksum
- Desktop updates use one signed index and one signed descriptor per platform, attached to the same release
- The Android updater reads the `-mobile` releases

See [desktop updates](docs/fork-classic-updates.md) for signing and compatibility, and the [mobile readme](mobile/readme.md#android-releases) for Android.

---

## Community & support

- ⭐ **Star this repo** to follow along. Alera ships often
- 🌱 **Original project:** [leynier/alera](https://github.com/leynier/alera)
- 📜 **License:** see [`LICENSE`](LICENSE)
- 🛡️ **Security:** see [`SECURITY.md`](SECURITY.md)
- 🤝 **Code of conduct:** see [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)

---

## Reference projects

Reference projects live under [`reference_projects/`](reference_projects/) and are **non-runtime** references for agentic development and orchestration patterns. Alera remains terminal-first and does not depend on any reference project at runtime.
