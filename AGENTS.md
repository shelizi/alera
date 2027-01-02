# AGENTS

## Scope

This file applies to the entire repository. Nested `AGENTS.md` files may add rules for a subdirectory; when they do, follow both the root file and the nested file.

This document defines contributor and agent governance only. It does not change runtime APIs, schemas, or protocol types.

## Core Operating Principles

- Prefer clear, traceable work over implicit progress. Keep the user informed about what is being done, what remains, and any relevant blockers.
- Use these instructions by default. If a specific task requires a different approach, explain the reason clearly before deviating.
- Keep plans and outputs portable across agent runtimes unless the user asks for behavior tied to a specific tool.
- Avoid unnecessary complexity. Choose the simplest approach that satisfies the user's stated goal and preserves correctness.

## Task Tracking

- Agents MUST use the available task-tracking tool whenever the work has multiple steps, meaningful uncertainty, or a non-trivial implementation path.
- Track tasks as pending, in progress, and completed so the current state of the work stays explicit.
- Update the task list as work progresses, not only at the end.
- Keep task entries concrete and outcome-oriented. Each task should describe a verifiable unit of work.
- When new work is discovered, add it to the tracker instead of relying on memory.
- When a task becomes irrelevant, mark or explain it rather than silently dropping it.
- Before finishing, reconcile the tracker with the actual work completed and call out anything intentionally left undone.

## Code Generation Workflow

- Riverpod providers MUST use code generation (`riverpod_generator`) rather than hand-written provider declarations.
- This repository does NOT use a `build_runner` watcher. Agents MUST NOT run `build_runner watch` or keep any background code-generation process alive.
- When a planned batch of edits touches Riverpod, Drift, or `dart_mappable` generated surfaces, agents MUST finish the planned edits first and then regenerate code once for the whole batch with `dart run build_runner build`. Do not regenerate after every individual edit.
- The one-shot generation MUST run before `dart format`, `flutter analyze`, and tests, so formatting, static analysis, and test runs always see the final generated code.
- After generation, run `dart tool/ci/normalize_generated_eof.dart` from the root (or `dart ../tool/ci/normalize_generated_eof.dart .` from mobile) before formatting. This canonicalizes the extra trailing newline emitted by dart_mappable without editing generated bodies.
- Agents MUST verify the regenerated files are included alongside the source changes that produced them.

## Dependency Injection And Module Boundaries

- Alera uses Riverpod as the Flutter composition root. Do not add another DI framework or a global service locator unless there is a demonstrated requirement Riverpod and constructor injection cannot satisfy.
- Provider functions may `read`/`watch` other providers to construct objects. Ordinary domain and application services, owners, coordinators, repositories, and ports SHOULD NOT depend on `Ref`, `WidgetRef`, `ProviderContainer`, or provider globals. A Riverpod `Notifier` may use Riverpod as part of its state-owner role, but substantial reusable logic should be delegated to constructor-injected collaborators when it can be tested independently.
- Prefer constructor injection for long-lived collaborators. Required dependencies must be explicit, immutable where practical, and scoped to the feature that owns them.
- Apply interface segregation before introducing fakes for broad infrastructure. Inject the smallest capability the consumer actually needs, such as `GitDiffQueryPort` instead of the complete `GitBackend`. One production implementation may implement several capability ports; splitting an interface does not require duplicating the implementation.
- Good DI boundaries include database/store access, filesystem I/O, Git, network/RPC clients, process execution, clocks, notifications, clipboard/window/OS integration, repositories, and mutable shared-state owners. Do not wrap pure parsers, mappers, formatters, DTOs, value objects, or pure algorithms in interfaces only to satisfy a DI pattern.
- Do not introduce giant `AppServices`, `Dependencies`, `ServiceLocator`, or similar bags that hide coupling. If several collaborators always belong to one owner, use a narrowly named feature dependency set such as `WorkbenchCatalogDependencies`.
- Presentation code should not own application request lifecycle state such as cache generations, cancellation tokens, pagination coordination, stale-result suppression, or mutation orchestration when that state can live in an application controller/owner and be tested without widgets.
- Unit tests for application services SHOULD instantiate the unit directly with small fakes/stubs and SHOULD NOT require Riverpod or Flutter bindings unless the unit itself is a Riverpod state owner. Use `ProviderContainer(overrides: ...)` primarily for provider-wiring tests and `ProviderScope` primarily for widget/integration tests.
- Rust does not use a DI framework. Pass narrow capability references/traits or purpose-built request contexts to handlers instead of making every domain handler depend on a complete `ServerActor` or another broad owner when only a subset is required. Preserve shared transaction, SQLite pool, runtime-host, process, and lifecycle ownership boundaries while splitting interfaces or modules.
- When refactoring for testability, first identify the true owner, list the effects it uses, separate pure logic from effectful dependencies, move provider/global lookup to the composition root, inject narrow ports, then add direct unit tests. A refactor is incomplete if a test still has to implement dozens of unrelated methods from a giant interface for a unit that uses only a few operations.
- Follow `skills/alera-di-architecture/SKILL.md` for the reusable DI/refactor workflow and its review checklist.

## Dart Language

- Own packages use Dart 3.13.2 with Flutter 3.47.2. Follow the source conventions and generator exceptions in `docs/dart-3.13-modernization.md`; do not modernize vendored sources or manually rewrite generated bindings.
- Prefer primary or concise constructors when their argument names, annotations, defaults, initialization order and constant behavior remain unchanged. Keep explicit mapped fields when moving them would reorder serialized keys.
- Use `Future.pause` for callback-free waits and typed `List.unmodifiableOf` / `Map.unmodifiableOf` for compatible inputs. Preserve event-loop scheduling, copying and immutability.
- Keep CPU-heavy work behind the existing asynchronous isolate and native boundaries. Synchronous isolate APIs are not a replacement for background UI work.

## Native Rust Layer

- Git operations MUST go through the `GitBackend` boundary (`lib/src/shared/infra/git/`), not by spawning the `git` binary via `ProcessRunner`. The production implementation `RustGitBackend` calls the Rust API; local operations use `git2` (libgit2) and the networked ones (`clone`, `fetch`, `pull`, `push`) are delegated to the `git` CLI through `alera_core::git::git_in_dir` so the system credential helper keeps working. That helper is the only place those invocations are built: it pipes stdio, sets `GIT_TERMINAL_PROMPT=0` (nothing can answer a terminal prompt there, and on Windows there is no console to draw one on), and spawns through `alera_core::child_process::suppress_console_window`.

## Spec-Driven Planning

When planning is needed, use a spec-driven development flow. Do not jump straight from a vague request to implementation if important product or technical decisions are still undefined.

### Spec Discovery

- First clarify the desired behavior, success criteria, audience, inputs, outputs, constraints, and non-goals.
- Prefer discovering facts from the repository, environment, or existing documentation before asking the user.
- Ask targeted questions only for decisions that cannot be safely inferred.
- Convert ambiguous requests into explicit requirements before designing a solution.

### Design

- Define the implementation approach after the spec is stable.
- Identify affected interfaces, data flow, dependencies, storage, permissions, error handling, and compatibility constraints when relevant.
- Surface meaningful tradeoffs and choose a default when one option is clearly safer or simpler.
- Keep the design aligned with existing project conventions.

### Tasking

- Break the design into ordered, concrete tasks that can be implemented and verified.
- Include validation steps as first-class tasks, not as an afterthought.
- Present plans using the structure: spec, design, tasks, tests, and assumptions.
- Make the plan decision complete: another engineer or agent should be able to execute it without inventing missing requirements.

## Clipboard Usage

- Use the clipboard when it helps transfer commands, snippets, paths, reports, or other information to the user efficiently.
- Prefer native clipboard commands for the user's operating system:
  - macOS: `pbcopy` and `pbpaste`.
  - Windows PowerShell: `Set-Clipboard` and `Get-Clipboard`.
  - Linux Wayland: `wl-copy` and `wl-paste`.
  - Linux X11: `xclip` or `xsel`.
  - WSL: `clip.exe` when copying content into the Windows clipboard is appropriate.
- Tell the user what was copied, especially when the clipboard content is long or operationally important.
- Avoid placing secrets, tokens, credentials, personal data, or destructive commands on the clipboard unless the user explicitly asks for it or the task clearly requires it.
- If clipboard tooling is unavailable or unsafe in the current environment, provide the exact command or content for the user to copy manually.

## Test Scope

- While working on a branch, run `make test-changed`; it runs the tests that belong to the changes since `main`.
- Run every test before merging into `main`, before switching the Runtime Host and before a release.
- A report says which of the two was run.

## Git And Pull Requests

- Use Conventional Commit style for commit messages.
- Write commit messages and pull request titles in English unless the user explicitly requests another language.
- Commit messages and pull request titles MUST be lowercase.
- Prefer concise commit subjects that clearly describe the change, such as `fix: handle empty clipboard input`, `docs: update agent workflow rules`, or `chore: add repository instructions`.
- Keep pull request descriptions short and useful. Include a brief summary, validation performed, and any important risks or notes when relevant.
- Never add the agent as a coauthor, assisted-by, generated-by, or equivalent attribution in commits, pull requests, pull request descriptions, or related metadata unless the user explicitly asks for it.
- Keep changes scoped to the user request. Do not fold unrelated refactors into implementation work.
- This document SHALL remain organized with non-numbered section headers.

## Communication Expectations

- Be direct and specific. Explain decisions, blockers, and verification results in practical terms.
- Do not hide uncertainty. If something is assumed, say so.
- Keep progress updates short but useful during longer work.
- When implementation is complete, summarize what changed, how it was verified, and any remaining risk or follow-up.

## Local Windows Build Storage

- Local Windows compilation artifacts and caches MUST live at the root of a ready local fixed drive outside Dropbox. The preparer automatically selects the fixed drive with the most free space that has at least 20 GB available; override it with `ALERA_BUILD_STORAGE_ROOT` / `ALERA_CARGOKIT_TEMP_DIR` or `-StorageRoot` / `-CargoScratchDirectory` when needed. Before running raw Flutter, Dart code generation, native-asset preflight, Cargo, or tests in a checkout, run `& .\tool\development\prepare_windows_build_storage.ps1` in the same PowerShell session. The standard Windows setup, debug, `make rust-test`, Release, and Final-Link entry points run this preparation automatically.
- On the selected drive, use `<drive>:\c\n` for native Cargokit, `<drive>:\c\cli` for the bundled sidecar, and `<drive>:\c\t` for direct Cargo/debug/test builds. Keep these paths short for nested Vulkan/CMake builds. Local direct Cargo dev builds use line-tables-only debug information and incremental compilation; release-profile settings and outputs MUST NOT change. Incremental caches are not removed automatically: list them with `pwsh -File tool/development/clear_windows_cargo_incremental_caches.ps1`, inspect the paths, then rerun with `-Delete` only when they should be removed and no Cargo build or test is active.
- Flutter/Dart checkout-relative generated directories and local `.tools` use Windows junctions to per-checkout directories under `<drive>:\alera-build`; their physical contents MUST NOT be stored below Dropbox. Different checkouts MUST NOT share Flutter/CMake state. Local temporary files, pub cache, and sccache also use the selected `<drive>:\alera-build`.
- Flutter-required generated paths beneath Dropbox MUST have the Windows `com.dropbox.ignored` stream set to `1`, including junction paths. The preparation script repairs this attribute and `-CheckOnly` verifies it. Git `.gitignore` does not prevent Dropbox uploads. If Flutter requires a physical generated directory in the checkout, apply the Dropbox ignore attribute before generating its contents.
- Create local release build worktrees under the selected `<drive>:\alera-build\worktrees`. Preserve worktree source changes and active builds when cleaning or migrating existing caches. Do not remove source worktrees merely to recover their generated artifacts.
- After `flutter clean` removes a junction, run the preparation again before the next tool command. Verify with `pwsh -File tool/development/prepare_windows_build_storage.ps1 -CheckOnly`. Do not silently fall back to Dropbox, a network/removable drive, or a fixed drive below the free-space threshold.
- This local policy does not change Linux/macOS paths or GitHub Actions Windows storage; CI keeps its explicit `R:\c` scratch configuration.

## Worktree Safety

- Always read and edit files from the active working directory.
- Never follow absolute paths copied from another agent or another worktree unless they are revalidated in the current checkout.
- Before mutating git state, check for existing local changes and preserve user work.
- If `.git/index.lock` exists, confirm no git process is active before removing it.

## Code Comments

- Write code comments in English unless the user explicitly requests another language. This also holds when the conversation with the user is in another language.
- Add comments only when they explain a non-obvious reason: safety, platform behavior, compatibility, release constraints, or a design-system rule.
- Keep comments brief. Do not narrate what the code already says.

## Markdown Style

- Do not hard-wrap Markdown prose. Keep each paragraph or list item on one line unless the line break is semantically meaningful.
- Preserve explicit line breaks in tables, code fences, lists, and generated templates where Markdown syntax requires them.
- Never use em-dashes (`—`) anywhere in the repository: not in Markdown, code comments, UI copy, CLI output, or tests. Use a plain hyphen (`-`) instead.

## Naming

- Do not create vague modules named `helpers`, `utils`, `common`, `misc`, or similar dumping grounds.
- Name files and types after the domain concept they model, such as `workspace_folder_opener.dart` or `update_archive.dart`.
- If a file name starts feeling generic, split responsibilities before adding more code.
- Avoid files longer than 500 lines. When a file approaches that size, split it by concrete domain responsibility instead of adding more unrelated code.
- This file-length guideline is advisory in CI. `dart tool/quality/check_max_lines.dart` reports warnings by default; use `--strict` only when explicitly auditing file-size debt. Correctness and architectural checks remain blocking.

## Flutter UI Rules

- Visible UI copy MUST use title case for actions, buttons, menus, dropdowns, labels, and other controls. Descriptions, explanations, helper text, status messages, errors, notifications, and other prose MUST use sentence case, preserving proper nouns, product names, acronyms, and technical identifiers.
- The active app theme strategy SHALL remain dark-mode-only in this version.
- Typography MUST remain fixed to Inter for general text and JetBrains Mono for monospaced text. The one exception is a terminal of the web client on a touch device, which uses Iosevka Term because its half-em letters let a Chinese character fill exactly two columns.

## Cross-Platform Desktop Rules

- Alera targets macOS, Windows, and Linux.
- Use `Platform` checks or framework abstractions for platform-specific behavior; do not assume POSIX paths or commands.
- Use `path` package utilities for filesystem paths.
- Path spelling and comparison have one owner per language. On Windows, `std::fs::canonicalize` returns the verbatim `\\?\E:\...` form, which never compares equal to the plain `e:\...` form that git2, file URIs, pickers, language servers and the OS file manager report, and which `cmd.exe` refuses as a working directory (it silently runs in `C:\Windows` instead; every `ProcessRunner` command goes through the shell). Rust MUST canonicalize with `dunce::canonicalize`; `rust/clippy.toml` rejects `std::fs::canonicalize`, `Path::canonicalize` and `tokio::fs::canonicalize`. Dart MUST compare, contain, relativize or hand off paths from different sources through `lib/src/shared/infra/files/path_identity.dart` (`comparablePath`, `isSamePath`, `isPathWithinOrSame`, `relativePathWithin`, `withoutWindowsPathPrefix`); `test/unit/dart_path_identity_conformance_test.dart` rejects prefix literals anywhere else. Those helpers only rewrite paths in a Windows-style `p.Context`, because on POSIX `\\?\` is ordinary filename text. Roots stored before the switch are rewritten once by `RuntimeStore::normalize_verbatim_root_paths` when a host takes runtime ownership; `dunce` deliberately keeps a path verbatim when it has no safe plain spelling (UNC, over `MAX_PATH`, reserved names), so Dart comparisons still have to tolerate both forms.
- Keep terminal, process, workspace, updater, and release code explicit about platform support.
- UI shortcut labels must match the actual shortcut behavior for the current platform.

## Process And Terminal Safety

- Treat shell and terminal behavior as user-visible product behavior.
- A project folder is not trusted. On Windows a command named without a path MUST NOT be looked for in a working directory: resolve it with `alera_core::executable_search`, which searches only absolute PATH folders. `NoDefaultCurrentDirectoryInExePath` belongs only to the background commands of Alera: `windowless_command` adds it, and a child whose environment is cleared needs `protect_command`. It MUST NOT reach a terminal, an Agent, a setup or precheck command, an editor or any command the user wrote, because batch files call their neighbours by name: call `for_user_command` for those (`UserProcessRunner` in Dart). An Agent command typed into `cmd.exe` uses its full path (`typed_agent_command.rs`). Every Alera `main` calls `forget_inherited_protection` first.
- Do not assume a local shell exists when the code path could later support remote or constrained environments.
- A host-side lookup or spawn that depends on user configuration MUST resolve its environment through `rust/alera-cli/src/login_shell_environment.rs`, not `std::env` alone. The app starts the sidecar detached, so a GUI launch (Finder, Dock, a `.desktop` entry) hands it an environment with none of the user's shell rc exports and a PATH that omits Homebrew and every version manager. A terminal tab does not have this problem because the shell it launches sources those files itself, which is exactly why the two silently disagreed: quota lookups reported accounts as unconfigured that were configured, and CLIs as missing that were installed. `login_shell_variable` for a single value, `login_shell_command_environment` / `apply_login_shell_environment` for a spawn. The process environment always wins, so an explicit override is never masked, and Windows is exempt because user and system variables already reach GUI processes there. The hydrated map may hold API keys: it is memory-only and MUST NOT be logged or persisted. Whatever looks for an Agent for a Bot MUST search `program_search_path`, and MUST ask its version and start it with `path_for_program`, because a CLI installed with npm is a script that finds `node` on PATH.
- Remote AI Dictation runs in cancellable deferred sidecar jobs so network or Codex work never blocks the server actor. Runtime OpenAI-compatible Bearer tokens live in `AiDictationCredentialStore` (system keyring with a private mode-`0600` Linux fallback), are bound to the canonical provider origin, never enter settings or mobile payloads, and credential requests MUST stay local-client-only. Mobile `This Device` OpenAI transcription is separate: `MobileOpenAiDictationProvider` calls the API from the phone and reads an origin-bound token from `MobileAiDictationCredentialStore` in platform secure storage; `Paired Device` sends audio, URL and model but no token, and the runtime uses its own credential. Codex subscription dictation always goes through the authenticated experimental `codex app-server` realtime protocol in an ephemeral read-only thread with one whole-operation deadline, never by extracting Codex credentials or calling ChatGPT backend endpoints directly. `aiDictationRemoteProvidersV1` and the related request fields and verbs are additive and MUST NOT bump either strict protocol version; it MUST be advertised in both the desktop control file and `MOBILE_HELLO_CAPABILITIES`.
- Tests for command construction should verify Windows, Linux, and macOS variants when behavior differs.
- Windows Devin portable rewrites `HOME`, `USERPROFILE`, and `APPDATA` in its batch launcher. The Dart hook installer and Rust sidecar must resolve the same effective config: validate `DEVIN_PORTABLE_ROOT` or inspect the first `PATH` / `PATHEXT` command (including a Scoop shim), then target `<portable-root>/data/home/AppData/Roaming/devin/config.json`. Preserve standard-install precedence and user hooks; do not execute launcher probes, copy credentials, or override the agent's home.
- A test or development Host MUST NOT touch the agent settings of the user. A separate `--runtime-dir` or changed `HOME` is not enough: the home folder comes from the Windows API, and a Host writes the hooks that are on in its runtime and removes those that were switched off there. Hooks nobody ever chose in a runtime MUST be left alone, because `~/.claude/settings.json` and its siblings are shared with the Host of every other runtime, and older Hosts remove them. Build `alera-cli` with `--features isolated-host-conformance` and start it, and every Host test, with `ALERA_TEST_ISOLATED_HOST=1`. Unit tests get a home of their own from `rust/alera-cli/src/user_home.rs`, which is the only place that may ask for the folders of the user (`clippy.toml` and a source test reject `dirs::home_dir`), and an integration test starts `alera` through `alera_command()`, which sets `ALERA_TEST_HOME`. While Claude runs, the Host puts its hooks back within a minute when another program removed them and logs a warning (`agent_hook_watch.rs`). A test MUST listen only on this computer: Windows asks the user about the firewall for each new program that listens for others, and test programs have a new name after each build. Such a Host refuses any other address for the mobile gateway, and `sources_listen_only_on_this_computer` checks the sources. A test that needs more is `#[ignore]`d and run by hand with `ALERA_TEST_LISTEN_OUTSIDE=1`.
- The Host answers the folder trust question of a worker it just started (`worker_folder_trust.rs`), and only when the question names exactly the registered worktree of that work. A new layout in `folder_trust_prompt.rs` MUST come from a recorded screen, and any other question MUST stay with the user. See "Workers of Bots" in `docs/management-agent-bots.md`.
- The Host is the only place that tells a Bot about its workers (`bot_worker_tracking.rs`, `bot_wake_queue.rs`). An assignment MUST be stored before its Agent starts, an `uncertain` start or wake MUST NOT be retried, and `reported` MUST NOT be treated as success: only the Bot accepts its work. What a question needs to be decided belongs into its `details`, not into a second message, and the Host MUST link the card to the messages of the user it answers or say that the turn ended without an answer. A question to the user may be withdrawn by the lead, but an approval MUST only ever be decided by the user, and the Host MUST refuse an answer to a closed question. The button on a report only asks the lead to check it (`lead_check.rs`), and the apps let the user end work without a Bot only where there is no lead. A turn that ends while the Agent says that its own work still runs in the background is progress, not a report, and MUST be held for a limited time only (`bot_worker_background.rs`). Only its answer to a message of the Bot is told before, as `answered`, which is no report either. An `accepted` assignment never changes again: a later turn becomes, from its beginning, one new assignment that names it in `continues`, except for a short turn that a `<task-notification>` began. Its Agent stays reachable for `alera.message_worker` after its tab was closed or the Host was started again (`bring_back_worker`), and a refusal MUST name the reason and the next step, or a Bot starts another Agent. Work the lead gave to another Bot (`bot_lead_work.rs`) MUST NOT be handed on through Alera, and the Host refuses it by the turn, not by the instructions: a new management tool MUST be sorted in `hands_work_on`. That block MUST never reach the subagents built into an Agent program. What an ordinary conversation, a Bot and the lead may use is sorted once in `management_tool_access.rs`, for the list and for the check when a tool runs; a new tool MUST be added there, and the list MUST NOT be the only protection. Words typed in the Terminal of a worker are words of the user only with keys of a paired device that shows it (`terminal_typing.rs`). A local client names its own kind, so its input MUST NOT become a requirement, an answer or an approval unless the Host found a desktop app behind it (`desktop_peer.rs`, once for each connection; unknown on any failure). Every Job Object for a Terminal or Bot Worker MUST come from `process_group.rs`. No text may say this confirms the user, and a card closed this way MUST NOT read as an answer. A conversation reaches the lead only through `room_handoff.rs`: the words of the user MUST come from its stored history and never from the Agent, and the lead may read only a conversation that was handed over. A failure in this path is logged and never affects agent status or notifications. See "Workers of Bots" in `docs/management-agent-bots.md`. The group chat (`room_store.rs`, `room_*.rs` in the Host) is one chat for everything, and a project is only a filter on its messages. Its messages are never cleared away, so a query on them MUST use an index and not read all. It has one lead (`room_lead.rs`), a Bot that stays the same while the Agent behind it changes, so nothing may tie its instructions, memory or work to an Agent. It follows the same rules: a message MUST be stored as `sending` before it leaves, and events of workers MUST be posted in the transaction that changes the assignment. An answer MUST show every message it belongs to (`roomAlsoAnswered`), because a Bot reads messages in a row together. File names in messages are looked for beside the Host (`worktree_file_names.rs`), never while a page is read, and what a phone may read is decided only by `for_phone` in `room_mentioned_files.rs`.
- A file outside the project may only be opened by the user dropping it on the tabs or the editor of the desktop (`dropped_files.dart`, `native_dropped_files_ui.rs`). No Host request, phone, web client or Agent MUST be able to open or read one: Classic marks its tab with `privateFile`, GPUI treats every editor outside the project as private. See `docs/dropped-files.md`.
- A tab of the kind `webPreview` shows an HTML file of the workspace or a web address with the browser component of the system, and no browser may be shipped. The packages for it MUST stay on fixed versions that are at least 30 days old. Its page is not trusted: it MUST NOT get a JavaScript channel or any way to call Alera or the Host, and only `http`, `https` and the files `web_preview_files.dart` allows may load. The target is checked by `web_preview.rs` in `alera-core` and its Dart mirror `web_preview_target.dart`, which MUST stay the same. The browser MUST be closed while nobody can see the tab. On Linux the page opens in the default browser, because WebKitGTK MUST NOT become a requirement for starting Alera. See `docs/web-preview.md`.
- What a phone or browser may do with Bots is answered by `AccessDesk` (`management_access_desk.rs`) before the queue of the Host. The answer only tells, so every request that does something MUST still check the stored settings and device. Whatever changes the settings MUST call `saved`, and a client that is let go or revoked MUST be forgotten there, because the desk holds its connection open.
- The program of a Bot conversation belongs to a Worker process (`bot_worker.rs`), so it goes on when the Host is replaced. What the Agent is told and the state after it MUST leave in one `Commit`, and events MUST NOT be saved before that commit. New fields of the conversation `State` MUST be considered in `management_agent/keeping.rs`. A change of a saved type that an older snapshot does not fit needs a higher snapshot format. The snapshot holds the management MCP token and MUST stay in memory. A Bot gets the tools of a new Host only between two turns (`management_agent/newer_tools.rs`), and MUST keep its earlier ones when that fails. See "Bots Outlive The Host" in `docs/management-agent-lifecycle.md`.
- The settings of the lead and of the group chat are synchronized by the Host alone (`lead_settings_sync/` in `rust/alera-cli`), as a cloud document of its own. The apps only show the review, and nothing is applied or uploaded without it. A new field MUST be added to `document.rs`, to `cloud/src/configuration/bots.rs` and to both apps, and MUST NOT go into the first configuration document, because older clients refuse a document with a field they do not know. Conversations, memory, folders, sessions, paths and credentials MUST NOT enter it. `leadSettingsSyncV1` is additive. See "Lead And Group Chat" in `docs/configuration-sync.md`.
- Another Host of the account may connect only as far as the user of this one allows (`rust/alera-cli/src/terminal_host/peer_access`). The Host MUST check the permission again for every request and MUST NOT take a claim of the server for it. Requests of another Host MUST end in `peer_access/requests.rs`, never in the dispatcher of phones and apps, and a new kind of request has to be added there by name. The permissions are off by default, local-client-only and never synchronized. A profile that acts without asking needs its own consent, and nothing may widen a stored one. Work on another computer has the project ID `peer:<runtimeId>:<projectId>` in the group chat and is only shown there (`remote_room_work.rs`): its state MUST come from the events of that computer, and an app MUST NOT ask other computers while `room.peers` is missing. See `docs/peer-access.md`.
- External Agents (`terminal_host/external_agent`, `connectors`) are off until the user of this computer shares a project and confirms the connection. Only a local client opens or widens access. Running commands is a permission of its own for both the Agent and the project, is not a sandbox, and MUST stay bound to a live claim in the worktree of that work (`external_agent/commands`, see `docs/external-agents.md`). Every call MUST be checked by the Host again, and a change MUST check its claim under the lock of the worktree, which revoking, stopping and expiring also take. A connector sends only fixed words to its stored channel: no request or tool may name a target or text, and an unknown outcome MUST NOT be sent again. See `docs/external-agents.md`.
- Claude Code and Codex management chats run through the vendor program itself (`rust/alera-cli/src/management_native`), translated into the ACP vocabulary, so nothing outside that module may depend on the connection. `managementSessions.connection` is written with the launch fence and MUST NOT change for a conversation, not even as a fallback. The program does its own sign-in: Alera MUST NOT read its credentials, call the vendor API, modify the program or pose as a vendor client, and the management MCP token MUST travel over stdin only. A question that cannot be shown completely MUST be refused, never approved. See "Claude Code and Codex without an adapter" in `docs/management-agent-providers.md`.
- Cursor's hooks are delivered as a per-session plugin, never by writing the user's `~/.cursor/hooks.json`. `prepare_cursor` (`rust/alera-cli/src/agent_status/integration_config_cursor_overlay.rs`) mints a `.cursor-plugin/plugin.json` plus `hooks/hooks.json` under the runtime directory and a `cursor-agent` wrapper that re-execs with `--plugin-dir`, and it MUST run from `prepare_enabled_integrations`, which the launch path calls **after** it strips inherited Alera values. Anything the Flutter side injects into the launch environment is removed by that strip, so a Dart-built overlay silently never reaches the PTY - that is exactly how the previous plugin path was dead while only the global install worked. The wrapper drops its own directory from `PATH` before resolving `cursor-agent`, or it resolves to itself. Alera MUST NOT write a `permission` verdict to stdout for `preToolUse`, `beforeShellExecution` or `beforeMCPExecution`: an `allow` there replaces Cursor's own approval prompt. Silence is the right answer *for Cursor* and only for Cursor - empty stdout with exit 0 is a documented fail-open there, whereas Antigravity and Copilot owe a JSON reply on every event, which is why the shared script answers for those two agent types and not this one. It is also why Cursor may install `preToolUse` while Antigravity may not install `PreToolUse`: the difference is whether the agent treats a missing decision as an error. Every definition carries an explicit `timeout` because Cursor's default is 60s. `beforeShellExecution`/`beforeMCPExecution` mean waiting and their `after` counterparts mean working; registering only the `before` half leaves a long command marked as needing attention for its whole run. `sessionStart` MUST stay unregistered - it fires before any prompt and normalizes to working. Which events fire depends on how the CLI was started, verified against `cursor-agent 2026.08.04`: an interactive run emits `sessionStart`, `beforeSubmitPrompt`, `afterAgentResponse`, `stop`, `sessionEnd`, while `-p` emits none of `beforeSubmitPrompt`, `afterAgentResponse` or `stop`, so `sessionEnd` is the only event that ends a headless run and MUST stay registered. Tool events (`preToolUse`, `beforeShellExecution`, `afterShellExecution`, `postToolUse`, in that order) fire in both.
- Mistral Vibe expands `@path` in a prompt into that file's content before the model runs, which `--disabled-tools` does not cover. Every tool-free operation MUST therefore pass its prompt through `guard_vibe_prompt` and its output through `restore_vibe_output` (`rust/alera-core/src/native_ai_assist_contract.rs`, with the Dart mirror in `vibe_ai_assist.dart`). New Vibe terminals are started with `--session-id` so they can be resumed even when the hook is off. `vibe-acp` starts in a mode that edits files without asking, so Bots MUST request `ask`, and its MCP tool titles read `mcp_alera_management.alera_<tool>`. Plan usage comes from `_account/read` on `vibe-acp`; never read Vibe's credentials.
- Every request of the Host has one row in `rust/alera-cli/src/terminal_host/server/request_table/`: its name, route, whether a phone may send it, and the capability a phone looks for. For `mobile.management.*` the row also holds the accepted fields and the access it needs. It also says what the GPUI app may send through `native-management-bridge`: `on_desktop` shares the fields of the phone, and `desktop.rs` holds what only that app asks. A new request MUST be added there and nowhere else for these questions; one without a row stays refused for phones and that relay. The lists that announce capabilities are separate and keep their order. `request_policy_snapshot/` and `native_management_bridge/request_snapshot.txt` hold the answers from before the table, and a line there MUST change only when a permission or route is meant to change.

## Cloud Accounts And Mobile Push

- Alera accounts remain optional for every local feature. Google and GitHub identity, cloud sessions, mobile enrollment, and push delivery are additive capabilities and MUST NOT bump the strict terminal-host or mobile protocol versions.
- The cloud backend is an HTTP control plane only. It MUST NOT parse, proxy, or participate in the Alera terminal-host protocol; any future internet relay carries opaque end-to-end encrypted bytes.
- Provider client secrets, token-signing private material, refresh tokens, bearer tokens, and FCM registration tokens MUST NOT be committed, logged, or placed in release artifacts. The runtime stores account refresh credentials behind its credential-store boundary, and the mobile app uses platform secure storage.
- `account.*` requests remain local-client-only. The only mobile account bootstrap request is `mobile.cloudEnrollment.create`, and it uses the stable cloud installation id bound to the authenticated client by additive `mobile.hello.cloudDeviceId`, never an id supplied in that enrollment request. `mobile.cloudSubscriptions.refresh` may only ask the runtime to re-read its own authoritative count from Cloud; it never accepts a count or subscription claim from the phone.
- FCM tokens and per-runtime mobile subscriptions live in the cloud backend. A runtime emits idempotent domain events only after explicit runtime opt-in and never stores a phone's FCM token.
- Push payloads may contain the selected agent state plus project and workspace names. They MUST NOT contain prompts, commands, terminal input or output, source code, repository contents, or arbitrary orchestration text.
- Attention includes waiting and blocked agents, escalation and decision gates, and coordinator stall gates. Agent done and terminal exit remain separate default-off categories. Replayed snapshots, cooldown repeats, and nearby bursts MUST be damped before cloud delivery.

## Runtime Host Version

- The Runtime Host has its own version, `version` in `rust/alera-cli/Cargo.toml`, repeated in `rust/Cargo.lock`. It is what the app shows for the Host, and it is independent of the desktop and phone versions. It started at 1.0.0, above every app version that release builds used to stamp on it, because the app compares the two and offers an update only to a higher one. Release builds MUST NOT set `ALERA_BUILD_VERSION`.
- Every change to what ships in the Host (`rust/alera-cli/src` or `rust/alera-core/src`, tests excepted) MUST raise it before it reaches `main`, once per branch and not per commit. Raise the patch number for a fix or an internal change, the minor number for a new feature, request, field or setting, and the major number when a strict protocol version changes or an older app can no longer use the Host. A higher number sets the lower ones to zero.
- `dart tool/quality/runtime_host_version_guard.dart` fails when the sources changed since the version was last raised. It runs in PR checks. Run it before merging to `main` and before every release.

## Project Guards

- `python3 tool/quality/dependency_guard.py` compares lockfiles (`Cargo.lock`, `pubspec.lock`, and npm-family lockfiles including `package-lock.json`, `npm-shrinkwrap.json`, `bun.lock`, `yarn.lock`, and `pnpm-lock.yaml`) against the base branch and checks only added or changed third-party packages. Direct manifests and lockfile entries must pin exact versions (or 40-char commit SHAs for git dependencies), and registry entries must carry a checksum/integrity hash. Release age must be at least 30 days, queried only from the ecosystem's official registry (`crates.io`, `pub.dev`, or `registry.npmjs.org`) sending only package name (and version where supported). Offline, missing, or unverified lookups fail as unverified (`無法確認`) and never pass. Exceptions live in `tool/quality/dependency_exceptions.json` and require a non-empty `reason`, a future `expires` date (`YYYY-MM-DD`), and explicit `allow` rules (`age`, `unpinned`, `unverified`).
- `python3 tool/quality/incremental_build_guard.py` checks `Cargo.toml`, Cargo config files (tracked and local `.cargo/config(.toml)`), and project/local/CI scripts to ensure debug and test Cargo incremental compilation is not disabled via profile settings, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_INCREMENTAL=0`, `CARGO_PROFILE_TEST_INCREMENTAL=0`, `-C incremental=no`, or `--no-incremental`. Release profiles are allowed, and explicit CI, benchmark, migration, and fixture exceptions live in `tool/quality/incremental_build_exceptions.json` with a `kind`, `pattern`, `reason`, and `max_matches`.
- Both guards and their unit tests run in the `static` job of `PR Checks` and locally via `make check-guards` (override base ref with `BASE=<branch>`).

## Build Flavors

- Alera builds in two flavors selected by the `ALERA_FLAVOR` environment variable: `dev` (default) and `release`.
- The `dev` flavor uses `dev.leynier.alera.dev` as bundle identifier / GTK `APPLICATION_ID`, `alera-dev` as Windows/Linux binary name, and `Alera Dev` as the display name in the Dock, taskbar, and window title. This lets a locally running dev build coexist with an installed release build without sharing user-data directories (which are keyed by bundle id / application id).
- The `release` flavor keeps bundle identifier `dev.leynier.alera` and display name `Alera`. Its on-disk executable is `Alera` on Windows (`Alera.exe`) and macOS (`Alera.app`, via `ALERA_PRODUCT_NAME`), while the Linux binary stays lowercase `alera` by POSIX convention. `desktop_updater` copies the macOS bundle to `dist/` under the lowercase pubspec package name (`alera.app`), so `release-cut.yml` renames it to `Alera.app` before packaging the release tarball. The release flavor MUST be selected by CI for any artifact intended to be installed by an end user. `.github/workflows/desktop-build.yml` and `.github/workflows/release-cut.yml` set `ALERA_FLAVOR: release` at the job env level.
- The makefile defaults `ALERA_FLAVOR` to `dev` and forwards `--alera-flavor` to `tool/debug/alera_debug.dart`. The debug tool regenerates `macos/Runner/Configs/Flavor.xcconfig` (git-ignored) before each `flutter run` and exports `ALERA_FLAVOR` so the Windows/Linux CMake branches and the Dart-side `kAleraFlavor` constant agree. `Flavor.example.xcconfig` documents the dev-flavor values for reference.
- Auto-update MUST remain disabled on dev builds regardless of any other flag. The guard lives in `effectiveAutoInstallEnabled` (see `lib/src/core/build_flavor.dart`) and is applied by `AleraUpdateConfig.fromEnvironment()`.
- The canonical flavor identity strings (`Alera`, `Alera Dev`, `dev.leynier.alera`, `dev.leynier.alera.dev`, and the `release` / `dev` selectors) live in `lib/src/core/build_flavor.dart`. The macOS xcconfig generator in `tool/debug/alera_debug.dart` imports them so the regenerated `Flavor.xcconfig` cannot drift from the runtime Dart constants.
- The generated `macos/Runner/Configs/Flavor.xcconfig` reflects whatever flavor was most recently prepared by `tool/debug/alera_debug.dart`. If a contributor wants to rehearse a release build locally after running a dev `make` target, they MUST re-prepare the release flavor first (e.g. `ALERA_FLAVOR=release make app-debug`) or delete `Flavor.xcconfig` - otherwise `flutter build macos --release` will inherit the stale dev override.

## Release And Update Rules

- GitHub Actions work must follow `.github/AGENTS.md`.
- Release script work must follow `tool/release/AGENTS.md`.
- Stable auto-update is enabled on macOS and Windows regardless of platform signing, because update integrity rests on the Ed25519-signed manifest and its per-artifact SHA-256, not on Developer ID or Authenticode. Platform signing governs what the OS shows on first launch, which is a separate concern. Linux is included too, but which installation may be replaced is decided at runtime rather than per platform, and both conditions are load-bearing. An installation a package manager owns MUST NOT be replaced in place: the deb and rpm payload lives under `/opt/alera`, `packageManagerInstallFromExecutablePath` attributes that prefix to `PackageInstallMethod.linuxSystemPackage`, and those updates keep going through apt or dnf, which is also what resolves GTK and related system libraries a raw `dpkg` transaction would not. A tarball installation replaces its own directory, which runs no package transaction and so needs no dependency resolution, but only after `canReplaceInstallDirectory` proves Alera can write there: failing part way through the swap is the one outcome that leaves the user with no app at all. The deb and rpm upgrade needs `sudo`, so it runs in the command terminal where a password prompt has a PTY, never in the detached shell Homebrew and Scoop use after the app has closed.
- Stable auto-update is additionally disabled whenever a package manager owns the installation. Homebrew, Scoop, and Chocolatey are detected from the resolved executable path in `lib/src/features/updater/domain/package_install_method.dart`, a pure function fed `Platform.resolvedExecutable` at the boundary; replacing the bundle behind the manager's back would leave its database naming a version that is no longer on disk. Homebrew and Scoop run their own upgrade through a detached system shell that waits for Alera to exit and reopens it (`package_manager_upgrade_script.dart`, `package_manager_update_launcher.dart`). Chocolatey MUST NOT: its upgrade needs elevation, and the UAC prompt would appear after Alera closed, so it keeps the copy-the-command path Linux uses. New package managers belong in that same enum and switch, never in an ad-hoc branch.
- Release automation must publish drafts first, verify all required assets and update manifests, and only then publish public releases.
- The desktop re-checks for a release every 15 minutes while the window is visible (`AleraUpdateCheckScheduler`), and parks while it is hidden: a check nobody can see the result of still costs a request, and on Linux still costs a composited frame. Returning to a visible window checks immediately rather than waiting out a fresh interval. A find is announced once per version, by the lasting notice of `AleraUpdateNoticeController` when Alera can install it and by a plain toast of `UpdateAvailabilityWatch` when it cannot, because the recurring check runs with nobody looking at Settings and a toast every 15 minutes for a release the user already declined is noise.
- The mobile app checks once per launch, Android only, and never auto-installs. It resolves the newest `vX.Y.Z-mobile` tag through the GitHub Releases API and offers the **universal** APK: per-ABI assets would need the device's ABI, which is a guess that fails on a device reporting several. Drafts and prereleases are skipped, because the release commit reaches `main` before the draft is published and a draft's assets 404 for everyone else. A failed check is silent: it is not worth interrupting a launch over a rate limit or a dead network.

## Diagnostics And Logging

- All three surfaces write rotating JSON Lines log files: the sidecar under `<runtimeDir>/logs/`, the desktop and mobile apps under `<applicationSupport>/logs/`. The canonical reference is `docs/diagnostics.md`.
- New diagnostics in the sidecar MUST use `tracing::warn!`/`error!`/`info!`, never `eprintln!`. The `println!`/`eprintln!` calls in `main.rs` and the `*_commands.rs` files are user-facing command output and stay as they are.
- Redaction lives in the sink, never at the call sites, because a diagnostics bundle is meant to be shared and a call site that forgets to mask is indistinguishable from one with nothing to mask. Register a newly minted secret with `register_secret` / `registerLogSecret` where it is created rather than trusting the pattern list.
- Crash reporting is opt-in and off by default, one Sentry project per surface. The switch is read inside `before_send`/`beforeSend` rather than by tearing the client down, so turning it off takes effect immediately, including on an already-running sidecar. DSNs are committed on purpose: a DSN is not a secret and ships inside the binary either way.
- The sidecar's panic hook MUST be installed before `sentry::init`, whose panic integration chains the previous hook. That ordering is what puts a panic in the local log file even when reporting is disabled or its upload fails.
- `logDirectory`, `crashReportingEnabled` on `status.get`, the `crashReporting` field on `configure`, and `hostDiagnosticsLogsV1` are additive and MUST NOT bump `aleraTerminalHostProtocolVersion`.
- Logging MUST NOT be able to stop the app from starting: every sink failure degrades to no file instead of throwing, and the settings applier falls back to defaults when settings are unavailable.

## Reference Projects

- `reference_projects/` contains non-runtime references for agentic development and orchestration patterns.
- `reference_projects/orca` is the primary reference for ADE-style collaboration, contribution workflow, release gates, and agent-facing project guidance.
- Reference projects MUST NOT become runtime dependencies of Alera.

## Documentation Maintenance

- After every feature, refactor, fix, or infrastructure change, explicitly consider whether `AGENTS.md`, nested `AGENTS.md` files, `readme.md`, `docs/`, `.github/CONTRIBUTING.md`, `SECURITY.md`, or release documentation need updates.
- If documentation does not need updates, mention that decision in the final summary or PR notes when the change is user-visible, architectural, process-related, release-related, or contributor-facing.
- Keep documentation aligned with implemented behavior. Do not document planned behavior as active behavior.

## Nested Instructions

Some agents do not read the instructions of a subfolder by themselves. Before changing a file, open every file of its row and follow it.

| Before changing | Read first |
| --- | --- |
| `rust/` (Runtime Host, `alera` CLI, native layer) | `rust/AGENTS.md` |
| `lib/`, `packages/`, `macos/`, `linux/`, `windows/` | `lib/AGENTS.md` |
| `lib/src/features/workbench/infra/terminal_host/`, or anything that changes how an app talks to the Host | `lib/AGENTS.md` and `rust/AGENTS.md` |
| `desktop_gpui/` | `desktop_gpui/AGENTS.md`, and the files it names |
| `mobile/`, `web_app/` | `mobile/AGENTS.md` or `web_app/readme.md`; `rust/AGENTS.md` too when the Host is involved |
| `landing/`, `test/`, `.github/`, `tool/release/` | the `AGENTS.md` of that folder |

- `rust/AGENTS.md` applies under `rust/`.
- `lib/AGENTS.md` applies under `lib/`, `packages/`, `macos/`, `linux/` and `windows/`.
- `desktop_gpui/AGENTS.md` applies under `desktop_gpui/`.
- `landing/AGENTS.md` applies under `landing/`.
- `mobile/AGENTS.md` applies under `mobile/`.
- `test/AGENTS.md` applies under `test/`.
- `web_app/readme.md` describes the browser client. The folder is not named `web/` because Flutter reserves that name for the root package. It reuses `mobile/` only through `package:alera_mobile/remote_client.dart`.
- `.github/AGENTS.md` applies under `.github/`.
- `tool/release/AGENTS.md` applies under `tool/release/`.
