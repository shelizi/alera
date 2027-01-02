<h1 align="center">
  <img src="assets/logo/alera-logo.png" alt="" width="64" valign="middle" /> Alera
</h1>

<p align="center">
  <img src="https://img.shields.io/badge/Downloads-Windows%20x64%20%7C%20macOS%20Apple%20silicon%20%7C%20Android-blue?style=for-the-badge" alt="Downloads for Windows x64, macOS Apple silicon, and Android" />
  <img src="https://img.shields.io/badge/Linux-source%20only-lightgrey?style=for-the-badge" alt="Linux source only" />
  <img src="https://img.shields.io/badge/Built%20with-Flutter%20%2B%20Rust-3DDC84?style=for-the-badge&amp;logo=flutter&amp;logoColor=white" alt="Built with Flutter and Rust" />
  <img src="https://img.shields.io/badge/Engine-Ghostty%20VTE-111111?style=for-the-badge" alt="Ghostty VTE engine" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue?style=for-the-badge" alt="MIT License" /></a>
</p>

<p align="center"><strong>Give work to a team of coding agents in one conversation.</strong></p>

<p align="center">
  <a href="#install"><strong>Get Alera</strong></a> &nbsp;·&nbsp;
  <a href="https://github.com/shelizi/alera/releases">Releases</a> &nbsp;·&nbsp;
  <a href="docs/classic-bots-v1.md#group-chat">Group Chat Guide</a> &nbsp;·&nbsp;
  <a href="roadmap.md">Roadmap</a> &nbsp;·&nbsp;
  <a href="todo.md">To-do List</a>
</p>

Tell the lead what you want in Group Chat. The lead breaks it into assignments and uses available quota information to choose among agents such as Claude Code, Codex, and Antigravity. Each worker can use its own Git worktree. Questions and reports come back to the same chat, where the lead can check the results before accepting the work and merging the branches.

<p align="center">A fork of <a href="https://github.com/leynier/alera">leynier/alera</a>.</p>

## Why Alera

You can describe the outcome once, keep parallel changes in separate worktrees, and see what needs your attention in the conversation where you assigned it. The lead uses the agents installed on your computer and can follow workers you started yourself.

For example, in a demo project called Paper Kite:

1. **Ask.** “Add a CSV export, cover it with tests, and merge once both branches have been checked.”
2. **Dispatch.** The lead checks available quotas and gives Codex the export and Claude Code the tests, each in a separate worktree. It can pass the agreed CSV format to both workers.
3. **Check.** Both workers report in Group Chat. The lead inspects the changes and verification evidence, asks for any fixes, and accepts each assignment after checking it.
4. **Merge.** The lead records the required checks for the current branch tips and merges the checked branches through a merge batch.

```mermaid
flowchart LR
    Request["One request in Group Chat"] --> Lead["Lead assigns work"]
    Lead --> Export["Codex: export worktree"]
    Lead --> Tests["Claude Code: tests worktree"]
    Export --> Check["Lead checks reports and changes"]
    Tests --> Check
    Check --> Merge["Lead merges checked branches"]
```

![Group Chat in Paper Kite shows a CSV export request, the lead assigning two worktrees, and the Codex and Claude Code work cards](assets/product/group-chat-dispatch.webp)

## Supported CLI agents

Alera runs terminal-based agents in their own PTYs. The integrations below provide launch or activity tracking support. Feature coverage depends on the agent.

<p align="center">
  <a href="https://docs.anthropic.com/claude/docs/claude-code"><kbd><img alt="" src="assets/agents/claude.svg" width="16" valign="middle" /> Claude Code</kbd></a> &nbsp;
  <a href="https://github.com/openai/codex"><kbd><img alt="" src="assets/agents/codex.svg" width="16" valign="middle" /> Codex</kbd></a> &nbsp;
  <a href="https://ampcode.com/manual#install"><kbd><img alt="" src="assets/agents/amp.png" width="16" valign="middle" /> Amp</kbd></a> &nbsp;
  <a href="https://antigravity.google/docs/cli-overview"><kbd><img alt="" src="assets/agents/agy.png" width="16" valign="middle" /> Antigravity (Agy)</kbd></a> &nbsp;
  <a href="https://opencode.ai/docs/cli/"><kbd><img alt="" src="assets/agents/opencode.png" width="16" valign="middle" /> OpenCode</kbd></a> &nbsp;
  <a href="https://cursor.com/cli"><kbd><img alt="" src="assets/agents/cursor.png" width="16" valign="middle" /> Cursor</kbd></a> &nbsp;
  <a href="https://docs.github.com/en/copilot/how-tos/set-up/install-copilot-cli"><kbd><img alt="" src="assets/agents/copilot.svg" width="16" valign="middle" /> GitHub Copilot</kbd></a> &nbsp;
  <a href="https://pi.dev"><kbd><img alt="" src="assets/agents/pi.svg" width="16" valign="middle" /> Pi</kbd></a> &nbsp;
  <a href="https://x.ai/cli"><kbd><img alt="" src="assets/agents/grok.png" width="16" valign="middle" /> Grok Build</kbd></a> &nbsp;
  <a href="https://devin.ai"><kbd><img alt="" src="assets/agents/devin.svg" width="16" valign="middle" /> Devin</kbd></a> &nbsp;
  <a href="https://fx.sh"><kbd><img alt="" src="assets/agents/fx.svg" width="16" valign="middle" /> fx</kbd></a> &nbsp;
  <a href="https://docs.mistral.ai/vibe/code/cli"><kbd><img alt="" src="assets/agents/vibe.svg" width="16" valign="middle" /> Mistral Vibe</kbd></a>
</p>

OpenCode v1 and OpenCode 2 are separate agent types. Other CLIs can run in a regular terminal. [Agent capability matrix](docs/agent-capability-matrix.md)

## Coordinate work in Group Chat

### Dispatch

Give each worker a clear assignment and keep parallel edits in separate worktrees.

- **Choose agents with room to work.** Use quota readings and estimated usable time to decide who should take the next assignment. Estimates depend on recent observations. [Agent quotas](docs/agent-quotas.md#lead-quota-checks-and-thresholds)
- **Set the order up front.** Configure **Dispatch Order** for workers, a separate **Lead Agent Order** for quota failover, and the worker limits that fit your project. [Bots and Group Chat](docs/classic-bots-v1.md#group-chat)
- **Use another approved computer.** Through a self-hosted server, share selected projects, worktrees, and profiles with approved computers on the same account. With compatible Hosts and permissions, the lead can send work to a chosen computer, follow up, and review results. [Work from other computers](docs/peer-access.md)

![Synthetic Codex and Kimi five-hour and weekly balances shown beside Group Chat](assets/product/group-chat-quota.webp)

### Stay in control

See what needs your attention and decide when a result is ready to integrate.

- **Find the assignment that needs review.** Work cards show state, reports, and links to the worker's terminal. The list above the composer takes you to unaccepted work. Ask for a check or accept work you control when it is ready. [Bots and Group Chat](docs/classic-bots-v1.md#group-chat)
- **Unblock a worker from chat.** Answer a question card with its offered choices or your own words. Review the answers before sending when several questions arrive together. [Questions with choices](docs/management-agent-group-chat.md#questions-with-choices)
- **Check related branches before integrating them.** A merge batch records verification, review, and test checks for each branch tip. If a branch tip moves, the required checks must cover the new commit before it can merge. [Merge batches](docs/management-agent-bots.md#merge-batches)

![Expanded Codex report in Paper Kite lists six passing CSV checks and offers Ask the Lead to Check](assets/product/group-chat-review.webp)

### Keep context

Carry decisions forward so workers and the lead can pick up where the conversation left off.

- **Keep lasting instructions and follow-ups in reach.** Review standing rules in lead settings, record work in the Host's **Lead Todo List**, and post countdown or scheduled reminders into Group Chat. Bots can also keep their own purpose, memory, and schedules. [Standing rules](docs/lead-new-conversation.md#standing-rules) · [Bots and schedules](docs/classic-bots-v1.md#schedules)
- **Scan a plan or result.** Agents can include Mermaid diagrams and structured cards in chat. [Diagrams and cards](docs/management-agent-chat-visuals.md)
- **Ask about code in the editor.** Press `Ctrl+I` (`⌘I` on macOS) to ask about the current file or selection and review a proposed edit before applying it. [Editor Assistant](docs/chat-editor-context-20261231.md#editor-assistant-and-ctrli-rules-shared-by-both-apps)

![Browser diff review shows the CSV escaping change before and after in the Paper Kite export worktree](assets/product/desktop-editor-assistant.webp)

The browser view shows the CSV escaping diff for review. The desktop Editor Assistant opens with the shortcut above.

### Work from anywhere

Step away from the desktop and pick up work from another screen.

- **Continue on Android or in a browser.** Open the Host's Group Chat, answer questions, and use the assignment controls allowed by paired-device permissions. The browser prototype requires a self-hosted server. [Android companion](mobile/readme.md) · [Browser client](web_app/readme.md)
- **Close the desktop window while agents work.** The Runtime Host owns the live terminals and reconnects them when the desktop reopens. After a reboot, Alera can restore saved tabs, layouts, and available scrollback. [Terminal session restore](docs/native-terminal-session-restore.md)
- **Try an external agent on a selected project.** An external agent can take work in an explicitly shared worktree through a self-hosted server's remote MCP endpoint. The trial is off by default and requires opt-in, project permissions, and connection confirmation. [External agents](docs/external-agents.md)

<p align="center">
  <img src="assets/product/phone-question-card.webp" alt="Group Chat in a phone browser shows the CSV header question, two choices, and an Other option with no answer selected" width="30%" />
  <img src="assets/product/web-work-handoff.webp" alt="Group Chat in Birch shows the request sent to Cedar and Cedar's CSV review report for Paper Kite" width="67%" />
</p>

## Desktop workbench

### Workspaces and terminals

Register or clone Git projects, create worktrees from branches or prompts, and group them into workspace sections. A project can copy files and run setup commands when a new worktree opens. [Workspace storage](docs/workspace-storage.md) · [Worktree setup](docs/worktree-setup-config.md)

Run agents in split terminals, save launch options in Agent Profiles, and use the multiline Terminal Composer for longer prompts. Global Agents shows working, waiting, and finished turns for supported integrations. [Agent capability matrix](docs/agent-capability-matrix.md) · [Agent hook status](docs/architecture.md#agent-hook-status)

### Files and editing

Browse files in Explorer, use Quick Open, search and replace across a workspace, and preview Markdown, images, Mermaid diagrams, and PDFs. Edit in Alera with syntax highlighting and opt-in language navigation, or open the same location in Zed or VS Code. [Architecture](docs/architecture.md)

### Source Control

Inspect and edit working-tree diffs, stage changes, commit, stash, browse the commit graph, and resolve conflicts. Browse pull request changes, comments, and CI checks on supported forges. Configure AI Assist to use Reading Diff or AI Code Review when you want help with a large change. [Git branch favorites](docs/git-branch-favorites.md) · [AI Assist](docs/architecture.md#ai-assist)

### Automations, dictation, and notifications

Schedule approved automations on the Host and inspect live CPU and memory by project, workspace, or terminal in Resource Manager. Desktop dictation can use local Whisper. [Resource Manager](docs/architecture.md#resource-manager) · [AI Assist](docs/architecture.md#ai-assist)

Android can deliver optional background notices for Group Chat and agent attention. Account-based push depends on deployment configuration. [Android background notices](docs/android-background-notices.md) · [Cloud service](cloud/readme.md)

## Architecture and performance

| Layer | Role |
|---|---|
| Flutter | Renders the desktop workbench, editor, and chat interface. |
| Rust | Runs the background Runtime Host, owns PTY sessions, and handles process and Git operations. |
| Ghostty VTE | Parses the terminal stream for terminal rendering. |

The desktop ships without Electron or bundled Chromium. The Runtime Host keeps long-lived terminal processes outside the UI lifecycle and uses SQLite for runtime state. See the [architecture guide](docs/architecture.md) and [performance notes](docs/performance.md).

## Install

This guide covers desktop **0.91.74** with Runtime Host **1.37.7** and Android **0.68.1**.

| Platform | Download |
|---|---|
| Windows x64 | [Desktop ZIP](https://github.com/shelizi/alera/releases/tag/v0.91.74) |
| macOS 14 or newer, Apple silicon | [Desktop archive](https://github.com/shelizi/alera/releases/tag/v0.91.74) |
| Android | [Universal APK](https://github.com/shelizi/alera/releases/tag/v0.68.1-mobile) |
| Linux | [Run from source](#run-from-source) |

The fork publishes Windows x64, Apple silicon macOS, and Android builds. Linux is source-only. There is no published iOS build. For the browser prototype, see [self-hosted browser deployment](cloud/deploy/private/README.md#browser-client-optional).

- **Windows.** Extract the entire ZIP to a writable folder and run `Alera.exe` alongside its bundled files. Windows may show a SmartScreen prompt for the unsigned build.
- **macOS.** Extract the archive and move Alera to Applications. After verifying the download against its release checksum, allow the unnotarized app under **System Settings > Privacy & Security** if macOS blocks the first launch.
- **Android.** Open the APK and allow installation from that source if prompted. Pair the phone in **Settings > Mobile Devices** on the desktop. [Android installation and pairing](mobile/readme.md#android-releases)

The desktop is available in English, Traditional Chinese, Simplified Chinese, and Japanese.

Check [GitHub Releases](https://github.com/shelizi/alera/releases) for downloads and checksums.

## Updates

- **Windows and macOS.** Use **Settings > Updates > Check for Updates**, then **Install Update**. Automatic checks can run when the window becomes visible and periodically while it stays visible. [Desktop update channel](docs/fork-classic-updates.md)
- **Android.** The app checks for a newer APK when it launches and offers it for manual installation. [Android releases](mobile/readme.md#android-releases)
- **Source builds.** Update the checkout and rebuild. Development builds have automatic updates disabled.

## Run from source

Install Flutter 3.47.2 with Dart 3.13.2, Git, Rustup, and Zig 0.16.0. Install the platform toolchain below before running the desktop app. Local builds default to **Alera Dev**, which can run alongside the installed release.

```bash
git clone https://github.com/shelizi/alera.git
cd alera
```

### Windows

Install Visual Studio 2022 with **Desktop development with C++**, a Windows 10 or 11 SDK, and PowerShell 7. From the checkout, run the setup script to check the toolchain, initialize the required submodules, and resolve dependencies. [Windows build storage](docs/windows-build-storage.md) · [Contributor setup](.github/CONTRIBUTING.md#windows)

```powershell
pwsh -File tool/development/setup_windows.ps1 -InstallMissingTools
flutter run -d windows
```

### macOS

Install Xcode and its command-line tools, plus CocoaPods. Run these commands from the checkout:

```bash
make init-submodules
flutter pub get
flutter run -d macos
```

### Linux

Install the [Linux development packages](.github/CONTRIBUTING.md#linux), including GTK, Clang, CMake, Ninja, and the Vulkan tooling listed in the guide. Run these commands from the checkout:

```bash
make init-submodules
flutter pub get
flutter run -d linux
```

### Android and browser

Use the [mobile setup guide](mobile/readme.md) to run the companion from source. Follow [browser build instructions](web_app/readme.md#build-for-a-server) to serve the web client with a self-hosted server.

For contributor workflows, see [AGENTS.md](AGENTS.md) and the [contributor guide](.github/CONTRIBUTING.md).

## What's next

See the [roadmap](roadmap.md) for current status and direction, and the [to-do list](todo.md) for upcoming and later work.

## License and acknowledgments

Alera is available under the [MIT License](LICENSE). See the [security policy](SECURITY.md) and [code of conduct](CODE_OF_CONDUCT.md).

- **[Alera](https://github.com/leynier/alera)**, the original project for this fork
- **[Orca](https://github.com/stablyai/orca)**, the primary inspiration for worktree-oriented, multi-agent product thinking
- **[Ghostty](https://ghostty.org/)**, the terminal engine used in Alera
- **[xterm.js](https://xtermjs.org/)**, an ecosystem reference for terminal compatibility
- **[Flutter](https://flutter.dev/)**, the framework behind the desktop UI
- **[Drift](https://drift.simonbinder.eu/)** and **[desktop_updater](https://pub.dev/packages/desktop_updater)**, used for local persistence and desktop updates

See the [reference projects](reference_projects/) for optional source references used in development.
