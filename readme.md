# Alera

<img src="assets/logo/alera-logo.png" alt="Alera logo" width="64" />

**Give work to a team of coding agents in one conversation.** Tell the lead what you want in Group Chat. The lead breaks it into assignments and uses available quota information to choose among agents such as Claude Code, Codex, and Antigravity. Each worker can use its own Git worktree. Questions and reports come back to the same chat, where the lead can check the results before accepting the work and merging the branches.

[Install](#install) · [Releases](https://github.com/shelizi/alera/releases) · [Bots and Group Chat](docs/classic-bots-v1.md#group-chat) · [Roadmap](roadmap.md) · [To-do list](todo.md)

Alera is a fork of [leynier/alera](https://github.com/leynier/alera).

## Why Alera

You can describe the outcome once, keep parallel changes in separate worktrees, and see what needs your attention in the conversation where you assigned it. The lead uses the agents installed on your computer and can follow workers you started yourself.

For example, in a demo project called Paper Kite:

1. **Ask.** “Add a CSV export, cover it with tests, and merge once both branches have been checked.”
2. **Dispatch.** The lead checks available quotas and gives Codex the export and Claude Code the tests, each in a separate worktree. It can pass the agreed CSV format to both workers.
3. **Check.** Both workers report in Group Chat. The lead inspects the changes and verification evidence, asks for any fixes, and accepts each assignment after checking it.
4. **Merge.** The lead records the required checks for the current branch tips and merges the checked branches through a merge batch.

## Coordinate work in Group Chat

- **See what still needs review.** Work cards show state, reports, and links to the worker's terminal. The list above the composer takes you to unaccepted work. Acceptance is a separate action after review. [Bots and Group Chat](docs/classic-bots-v1.md#group-chat)
- **Unblock a worker from the conversation.** Answer a question card with its offered choices or your own words. Review answers before sending when several questions arrive together. [Questions with choices](docs/management-agent-group-chat.md#questions-with-choices)
- **Match work to available quota.** Set a dispatch order and let the lead consider provider quota readings when choosing a worker. A separate lead order supports failover. Estimates of usable time depend on available readings and observed usage. [Agent quotas](docs/agent-quotas.md#lead-quota-checks-and-thresholds)
- **Carry instructions into the next conversation.** The lead can keep standing rules from your instructions when it starts a fresh conversation. Review or disable those rules in lead settings. [Standing rules](docs/lead-new-conversation.md#standing-rules)
- **Keep follow-ups visible.** Use the Host's Lead Todo List and send countdown or scheduled reminders to Group Chat. Persistent Bots can also keep their own purpose, memory, conversations, and schedules. [Bots and schedules](docs/classic-bots-v1.md#schedules)
- **Review related branches before integrating them.** A merge batch records the required verification, review, and test checks for each branch tip. When the branch tip changes, the checks must cover the new commit before the batch can merge it. [Merge batches](docs/management-agent-bots.md#merge-batches)
- **Send work to an approved computer.** Connect computers on the same account through a self-hosted server and choose which projects, worktrees, and profiles to share. With compatible Hosts and permissions, the lead can dispatch to a chosen computer, follow up, and review results. [Work from other computers](docs/peer-access.md)
- **Pick up work from a phone or browser.** On Android or in the browser prototype, open the Host's Group Chat, answer questions, and manage assignments when paired-device access permits it. Browser access requires a self-hosted server. [Android companion](mobile/readme.md) · [Browser client](web_app/readme.md)
- **Bring in an external agent for a trial.** External agents can work in an explicitly shared worktree through a self-hosted server's remote MCP endpoint. This feature is off by default and requires opt-in, project permissions, and connection confirmation. [External agents](docs/external-agents.md)
- **Make plans and results easier to scan.** Agents can include Mermaid diagrams and structured cards in chat. [Diagrams and cards](docs/management-agent-chat-visuals.md)
- **Ask about code where you are editing.** In the desktop editor, press `Ctrl+I` (`⌘I` on macOS) to ask about the current file or selection and review a proposed edit before applying it. [Editor Assistant](docs/chat-editor-context-20261231.md#editor-assistant-and-ctrli-rules-shared-by-both-apps)
- **Close the window while agents keep working.** The background Runtime Host owns the terminals. Reopening the desktop reconnects to running sessions while the Host stays up. After a reboot, saved tabs, layouts, and available scrollback can be restored. [Terminal session restore](docs/native-terminal-session-restore.md)

<p align="center">
  <img src="assets/product/mobile-pair.webp" alt="Android companion showing workspaces and an agent awaiting input" width="47%" />
</p>

## Desktop workbench

- **Keep changes isolated.** Register or clone a Git project, create worktrees from branches or prompts, and open agents in separate terminals. Use workspace sections and project setup commands to organize recurring work. [Workspace storage](docs/workspace-storage.md) · [Worktree setup](docs/worktree-setup-config.md)
- **Use the CLIs you already know.** Run any CLI in a terminal, use saved Agent Profiles, and see working or waiting states for agents with lifecycle integration. Split or search terminals, customize their appearance, and use the multiline Terminal Composer for longer prompts. [Agent capability matrix](docs/agent-capability-matrix.md) · [Architecture](docs/architecture.md)
- **Find and edit files in place.** Browse the explorer, search and replace across a workspace, preview Markdown and images, edit with optional language navigation, or open the location in Zed or VS Code. [Architecture](docs/architecture.md)
- **Review Git changes in the workspace.** Inspect and edit working-tree diffs, stage changes, commit, stash, browse the commit graph, and resolve conflicts. [Git branch favorites](docs/git-branch-favorites.md)
- **Review pull requests and checks.** Browse changes, comments, and CI status on supported forges. Reading Diff and AI Code Review can help triage changes when you configure AI Assist. [AI Assist](docs/architecture.md#ai-assist)
- **Dictate a longer prompt.** Desktop transcription can run locally with Whisper. [AI Assist](docs/architecture.md#ai-assist)
- **Run recurring jobs and see resource use.** Schedule approved automations on the Host and check live CPU and memory by project, workspace, or terminal in Resource Manager. [Architecture](docs/architecture.md) · [Agent quotas and usage](docs/agent-quotas.md)
- **Stay informed away from the desktop.** Android can deliver optional background notices for group chat and agent attention. Account-based push depends on deployment configuration. [Android background notices](docs/android-background-notices.md) · [Cloud service](cloud/readme.md)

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

Use Flutter 3.47.2 with Dart 3.13.2, Rustup, Git, Zig 0.16.0, and the native toolchain for your platform. See the [contributor setup](.github/CONTRIBUTING.md#local-setup) for Linux packages and other platform requirements.

```bash
git clone https://github.com/shelizi/alera.git
cd alera
make init-submodules
flutter pub get

# Choose one target.
flutter run -d macos
flutter run -d windows
flutter run -d linux
```

On Windows with Visual Studio 2022 and its **Desktop development with C++** workload, use the setup script before running the desktop target:

```powershell
pwsh -File tool/development/setup_windows.ps1 -InstallMissingTools
flutter run -d windows
```

Local builds use the **Alera Dev** flavor by default. See the [Windows build storage guide](docs/windows-build-storage.md), [architecture](docs/architecture.md), and [contributor instructions](AGENTS.md) for development details.

## What's next

See the [roadmap](roadmap.md) for current status and direction, and the [to-do list](todo.md) for upcoming and later work.

## License and references

Alera is available under the [MIT License](LICENSE). See the [security policy](SECURITY.md) and [code of conduct](CODE_OF_CONDUCT.md).

The original project is [leynier/alera](https://github.com/leynier/alera). The [reference projects](reference_projects/) inform the design and development workflow. Alera uses Flutter for the desktop interface, Rust for its native runtime, and Ghostty as its terminal engine. See the [architecture guide](docs/architecture.md).
