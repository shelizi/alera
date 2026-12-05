# Alera

Alera is the Android/iOS companion app for remote Alera work. It is a separate Flutter app so mobile plugins and platform manifests do not leak into the desktop app package.

Build with Flutter 3.47.2 / Dart 3.13.2 using Dart language 3.13. The minimum iOS version is 15.0, as required by the new Flutter toolchain; iOS dependencies continue to use CocoaPods rather than Swift Package Manager. See the [Dart modernization conventions](../docs/dart-3.13-modernization.md) for source and generator guidance.

## Current Surface

- Pair a host with a QR-first flow: scan the pairing QR from the desktop pairing dialog (torch toggle included), or paste the JSON payload from `alera mobile --json pairing create` through the manual entry sheet. A confirmation step shows the host identity, endpoint, and a live offer-expiry countdown, plus an optional device name before pairing. Failures surface as titled states (Invalid Offer, Offer Expired, Runtime Mismatch, Could Not Reach Runtime) with retry and manual-entry actions.
- Claim the pairing offer over the mobile WebSocket gateway and store the returned device token in platform secure storage.
- Authenticate with `mobile.hello`, then land on a dense workspace list mirroring the desktop sidebar. Shared view preferences cover grouping, project/workspace sorting, project/tag and workspace-kind filters, section collapse, project collapse, parent-workspace collapse, and pins; desktop initializes the shared runtime record and wins revision conflicts, while mobile search stays transient. Pull to refresh, the visible search toolbar, Pinned and All sections, project grouping, and the parent/child tree use the same runtime snapshot.
- Use the visible three-dot menu or long-press a workspace to rename, pin/unpin, assign or create tags, configure or unlink the parent, open the repository in the phone browser, copy the host path, sleep the workspace, or remove a managed workspace. Sleep always confirms, then closes every tab and terminal session for that workspace without deleting its branch or files. Runtimes released before this behavior may retain tabs after Sleep until the host is updated. Removal follows the shared confirmation preference and only offers branch deletion for Alera-created branches, never reused branches. The New Workspace flow supports branch selection, source branch, existing-branch reuse, name, and parent workspace. The full parity surface requires `mobileWorkspaceSidebarParityV1`; older runtimes show an update-required state instead of a reduced workspace UI.
- Rename terminal and non-terminal tabs from the tab action sheet. Terminal chips follow OSC 0/2 title changes for every running session, including tabs not selected on the phone, while manual renames keep priority. This live synchronization uses `mobileTerminalTitlesV1`; older runtimes continue showing the stored tab title. Non-terminal content remains unavailable on mobile, but its runtime-owned title stays synchronized with desktop.
- Open host Settings to manage the workspace directory, project/workspace removal confirmations, all nine agent-status hooks, CLI registration, and the `alera-cli` and `alera-orchestration` skills through Auto, npx, or bunx. These settings belong to the runtime and update live across desktop and mobile; Terminal Quick Keys stay local to the phone.
- Inspect quotas in a dedicated screen, refresh manually, and configure provider order, Claude Default and CCS profiles, and credential environment variable names. Quotas refresh on entry and every five minutes while visible, and secret values never leave the host.
- Refresh an individual quota account without clearing the other cards. Runtimes advertising `agentQuotaPartialRefreshV1` fetch only that provider/account; older runtimes fall back to the existing full snapshot query. The mobile protocol version remains unchanged.
- From a workspace's action sheet, search local branches and open the matching active workspace, or create a separate managed workspace reusing that branch (never checkout over an active workspace). On runtimes advertising `mobileWorkspaceDirectoryBrowseV1`, Browse Files opens a directory explorer with folder navigation, up to 200 entries per page, an optional hidden-file switch, and protected no-follow directory traversal. Older runtimes retain the Quick Open search picker. Text previews are limited to 512 KiB and never decode binary as text. Binary PNG, JPEG, GIF and WebP image files may be previewed up to 4 MiB using Flutter's local decoder with pan/zoom; SVG, PDF, remote images and arbitrary binary formats are not rendered. Every image chunk is checked for path/MIME/size consistency and expected magic bytes. Runtimes advertising `mobileWorkspaceTextEditV1` also support explicitly confirmed edits to *existing* strict UTF-8 files up to 256 KiB, using an expected SHA-256 precondition; changed host files trigger a recoverable conflict instead of overwriting another agent's edits. The editor confirms discard of unsaved drafts and never writes arbitrary paths. Newer hosts advertising `mobileWorkspaceTextCreateV1` also show New Text File inside the directory browser: creation is limited to a new, existing-folder-relative UTF-8 file up to 256 KiB, explicitly confirmed, and refuses name conflicts instead of overwriting an existing file. A failed operation keeps the phone's draft. Hosts advertising `mobileWorkspaceTextRenameV1` allow the phone to rename an *existing complete UTF-8 text file up to 256 KiB* within its current folder, using the read snapshot SHA-256 as a concurrency precondition. Both creation and rename deny Windows device names (e.g. `CON`, `COM1`), alternate data stream separators and reserved Alera temporary filenames, even when paired with Unix. The host reserves the new name without overwriting it and confirms both paths still refer to the same file before removing the old name; changed files and existing destinations are rejected. Hosts advertising `mobileWorkspaceTextTrashV1` additionally allow confirmed *recoverable* removal of the same strict UTF-8 files: SHA-256 is rechecked on the host, full content is persisted before unlink in a Runtime-owned recovery folder **outside** the repository, and the folder is separated by workspace ID. Browse Files provides Recoverable Files with a metadata-only list and explicit original-path restore. Existing files are never overwritten on restore. The store holds at most 64 files / 16 MiB per workspace; there is no automatic purge or permanent-delete RPC. Hosts advertising `mobileWorkspaceTextMoveV1` can move a fully read, writable UTF-8 file up to 256 KiB to a user-selected **existing directory in the same workspace**. The phone selects from the authenticated paginated directory browser and confirms the source and target; the host rejects stale SHA-256, protected paths/symlinks and existing target names. Moves use no-clobber hard links, preserve file identity/metadata and require the **same filesystem**; no cross-volume copy-and-delete fallback exists. Moving directories, arbitrary binary/large-file operations and irreversible deletion remain unavailable.
- Source Control shows up to 200 modified, added, removed, renamed or conflicted paths when the host advertises `mobileWorkspaceGitStatusV1`. Changed tracked files can open a bounded HEAD-to-worktree patch using `mobileWorkspaceFileDiffV1`; newly added files open a text preview. Newer runtimes advertising `mobileWorkspaceGitStageV1` support explicit-confirmation per-file Stage/Unstage (only for regular modified/new/deleted files, not rename/conflicts), updating only the Git index and never resetting working content. `mobileWorkspaceGitHistoryV1` adds a read-only Commit History screen scoped to the selected worktree HEAD, showing the latest 60 commits (expandable to 100), full messages, authors and parent hashes, with copyable commit SHA. Runtimes advertising `mobileWorkspaceGitCompareV1` also support read-only comparison of a commit to its first parent or two selected HEAD-reachable commits, with at most 200 changed paths and 512 KiB for each selectable colored file patch. Unified patches now additionally highlight exact intraline character changes for small, unambiguous one-to-one removed/added groups. Pairing is Unicode-safe and capped at eight lines per group / 4096 UTF-16 units per line; unclear or oversized groups keep the existing line coloring. Raw Git text remains fully selectable and unchanged. The phone cannot execute arbitrary Git commands; Reset remains unavailable. Older runtimes hide unsupported entry points.
- Workspace rows show an aggregate agent count and highest urgency. Tapping a workspace opens its tabs screen, where each tab also shows its agent status for Codex, Claude, Copilot, Cursor, Antigravity, OpenCode, Pi, Amp, and Grok. Tabs remain horizontally scrollable with one tab visible at a time and no splits on the phone. The `+` button creates numbered terminal tabs, and chip delete closes a tab and terminates its session. The full-screen terminal uses the vendored Flutter `xterm` with JetBrains Mono, attaches with the measured viewport, and forwards resizes as the keyboard opens and closes.
- Terminal input has two modes per tab: compose (default), where you type a full command in a field and send it as one write (long-press Send offers sending without a newline), and direct, an opt-in toggle that streams every keystroke straight to the PTY. A configurable quick-key bar sits above the keyboard in both modes with Esc, Tab, Shift+Tab, arrows, and Ctrl combos; keys can be reordered, hidden, or extended with custom key combos (Ctrl/Alt/Shift plus any key) from the Terminal Quick Keys screen, persisted across launches.
- Opening a terminal claims its viewport (the mobile presence lock): the PTY resizes to the phone screen, the desktop pane shows a banner naming the driving device with Take Back actions, and desktop resizes are held for later instead of fighting the phone. When the desktop takes the terminal back the phone returns to the workspace list; detaching or losing the connection releases the claim and restores the desktop dims automatically. Feature-detected through the `terminalDriverPresence` runtime capability.
- Host status, projects, and branch summaries remain available under Host Details.
- Keep multiple Alera account sessions in platform secure storage. Settings > Accounts asks a selected paired runtime for a one-time delegation and redeems it directly, without asking the phone to repeat Google or GitHub sign-in or making the user copy a second code. Enrolled runtimes are grouped under each account and control Attention, Done, and Terminal Exit notifications independently. Attention is enabled by default; Done and Terminal Exit are opt-in.
- Register one app-wide FCM token with every enrolled account, reconcile subscriptions after token rotation, and receive notification-plus-data messages while foregrounded, backgrounded, or terminated. Foreground messages always use an Alera local banner. Tapping a message resolves the terminal first, then its workspace, then its paired host without opening an unrelated terminal when the original target is gone.

## Find in File

The text preview includes Find in file for the raw downloaded UTF-8 preview, including Markdown source. Literal search runs entirely on the phone, supports case matching and wrapping previous/next result navigation, and displays matching line/column numbers and highlighted excerpts. Results are virtualized; very long lines are clipped around each match, with selectable expanded context and an exact Copy line action. Search covers only the downloaded preview (at most 512 KiB), never requests additional data, and clearly indicates truncated previews and the 5,000-result limit. Binary previews do not expose this action. No Host update or additional authorization is required.

## Find and Replace in Editor

The text editor offers a local Find and replace toolbar with literal search, case matching, line-aware previous/next navigation, individual replacement, and confirmed Replace all. Replacements affect only the draft, preserve text outside the original matches, and reject output larger than 256 KiB in UTF-8. Replace all is disabled when the 5,000-result cap is exceeded rather than silently replacing a subset. Confirmation is invalidated if the draft or query changes. Save still uses the original SHA-256 precondition and explicit confirmation; no new Host RPC or authorization is needed.

The editor also shows logical line numbers aligned to the actual wrapped text, a cursor line/UTF-16 column indicator, and a syntax-highlighting toggle for recognized code and configuration file types. Syntax highlighting reuses Classic's Dart grammar engine and runs on a debounced background isolate. Draft text, selection and IME composition are preserved; stale parse results are discarded. Unknown languages, drafts larger than 64 Ki UTF-16 code units, lines longer than 4,096 code units, or oversized/invalid syntax results fall back to plain text. Editing and saving retain the existing 256 KiB UTF-8 limit.

The editor actions menu provides Go to line, Undo, Redo, Indent, and Outdent. Undo and redo share Flutter's existing text history (with its normal short coalescing interval), including typed edits and local replacements. Indentation uses four-space tab stops, preserves selection direction and line endings, and refuses changes during active IME composition or beyond the edit-size limit. A hardware keyboard supports Ctrl/Command+F, Ctrl/Command+G, Ctrl/Command+S, Tab, and Shift+Tab while the draft editor is focused. Go to line and search matches reveal their actual positions in the wrapped editor.

Smart edit adds an indented newline action (hardware Enter or the editor's newline button/menu), preserving leading spaces/tabs and the nearby LF/CRLF convention. Native soft-keyboard Enter is left to the platform IME so its composition and undo behavior remain intact. Toggle comment uses the known language's line or block comment delimiters (Ctrl/Command+/), supports selected logical lines, preserves line endings and selection direction, and rejects nested block delimiters when wrapping. Strict JSON and unsupported languages do not offer this action.

Local outline offers a searchable, approximate declaration list for Rust, Python, Dart, JavaScript/TypeScript, Go and Markdown headings. It runs against a draft snapshot on a background isolate, uses lexical highlighting to filter code comment/string candidates, and skips fenced Markdown headings. It navigates exact UTF-16 symbol ranges only if the draft is unchanged, supports keyboard-inset-aware scrolling, and is limited to the first 1,000 symbols within the syntax input budget. This is not an LSP/Tree-sitter semantic outline.

## Search in Workspace

The directory browser offers Search in workspace on hosts advertising mobileWorkspaceContentSearchV1. Submit a literal single-line query (up to 256 UTF-16 units), optionally match case, and inspect highlighted results with UTF-16 line/column positions. Quick Open remains available from the search screen. The Host uses the existing authenticated read-only workspace root, no-follow reads, Git ignore rules, protected metadata and default Quick Open directory exclusions, and skips linked worktrees and binary files. No additional authorization is required.

The first implementation searches complete UTF-8 files up to 512 KiB, with a 64 MiB content budget, 30,000 walked entries, cooperative 12-second scan deadline, 200 matches and a 256 KiB result JSON budget. It reports skipped files and whether a limit was reached; a capped search is not exhaustive. Search runs in the existing deferred bulk lane with a single active content scan, never on the terminal actor. Result navigation rereads the file and verifies its decoded-text SHA-256 and exact match range. A stale result offers the current file without jumping to an incorrect position. The verified raw context list is virtualized and editable files can open the existing SHA-256-protected editor at the selected match.

## Batch staging and Git Stash

Source Control groups staged and unstaged changes separately. With `mobileWorkspaceGitBatchV1`, Stage visible / Unstage visible operate on the displayed eligible paths only (up to 200), not on hidden files. Every path is validated before one index write; conflicts, unsupported renames and paths outside the workspace are excluded or rejected. Unstage leaves working files intact. Mobile Git writes are serialized and the batch rechecks the disk index and HEAD before writing; independent external Git clients do not share that mutex.

On Hosts advertising `mobileWorkspaceGitStashV1`, Source Control > Git Stash lists the repository's latest 100 stashes. Save captures tracked staged/unstaged changes (including staged new files), without including ordinary untracked files. Apply restores a selected stash by its immutable commit OID and attempts to reinstate its staged state. It requires no other tracked changes and retains the original stash even on success. The Host rechecks workspace/branch/HEAD and stash membership; refresh after errors before retrying. With `mobileWorkspaceGitStashPreviewV1`, tap a stash or its preview button to inspect the separate staged and unstaged snapshots, using the shared searchable unified/split diff viewer (256 KiB per snapshot). Preview is read-only, even when the working tree has changes. Hosts advertising `mobileWorkspaceGitStashManageV1` additionally offer confirmed Pop and Drop. Pop requires no other tracked changes and removes the selected stash only after successful apply; Drop removes only the selected stash without modifying working files or the index. Removal resolves the unique immutable OID under a shared stash reference lock rather than trusting the displayed position. Duplicate identities and competing reference locks are rejected. A successful apply with unconfirmed removal is reported separately; refresh the shared stash list and Git status instead of retrying automatically.

Hosts advertising `mobileWorkspaceGitDiscardV1` allow explicitly confirmed single-file discard from the Changes group. The Host reviews the exact path, HEAD, index entry and current content before restoring the staged/index version. A second check and an exclusive Git index lock protect against intervening edits and staging; the existing index is never rewritten. Initially supported files are existing modified tracked UTF-8 text files up to 256 KiB, without special Git attributes or unsupported line-ending conversions. Untracked files, deletions, conflicts, renames, binary files and unsupported paths must be handled on desktop. Refresh after an unconfirmed result instead of retrying blindly. All these features use the existing paired-device authorization.

## Remote Git Synchronization

Source Control > Remote Sync is available on Hosts advertising `mobileWorkspaceGitSyncV1`. It shows the current local branch, HEAD, configured upstream and ahead/behind counts from the last fetched tracking refs. Select a configured remote to fetch its branch refs; the phone never supplies a URL or credentials. Search fetched remote-tracking branches to set upstream. Pull fetches the selected upstream remote and rechecks the original workspace, branch, HEAD and upstream before a fast-forward-only merge; it refuses local changes and divergent history. Push sends only the observed commit SHA to the configured upstream, without force, tags or submodule recursion. Publish sends the same local branch name to a selected configured remote, then fetches its tracking ref and sets upstream if the original branch is still unchanged. A failed or timed-out publish may have already pushed; refresh state before retrying. Fetch is limited to the standard remote-tracking namespace, and the mobile branch picker shows at most 512 fetched refs. Each Git command has a 90-second timeout; mobile sync operations are serialized on the Host. Existing configured Git credential helpers are used, without terminal prompts or returning raw Git diagnostics that might contain URLs or credentials. No additional mobile authorization is needed.

## Review and Commit Staged

On a Host advertising `mobileWorkspaceGitCommitV1`, open Source Control > Review & Commit Staged. Review the staged file list (first 200 paths, with the full staged file count) and tap a file to see its HEAD-to-index patch, rather than its current working copy. Write a commit message or choose Generate AI message; this uses the Host's existing AI Assist commit-message settings and Native's isolated, read-only Codex/Claude runner. The generated text remains editable. The Host verifies the exact branch, parent commit and index tree before generation, after generation and before committing. The commit advances only that branch to the reviewed immutable tree, without staging additional files, overwriting working files, amending or pushing. Ordinary commits require an existing local branch in a clean repository operation state and configured Git identity. As with desktop libgit2 commits, Git CLI hooks are not run; explicitly configured signed commits are refused rather than bypassing the signer. AI prompt generation retains Native's bounded staged-context limits. No extra authorization is required beyond the paired-device connection. If a result is not confirmed, check history and refresh the review before retrying.

## Switch Branch in Place

On supported Hosts, long-press a Git workspace and choose Switch Branch in Place, or use Switch on the Source Control current-branch row. The searchable local branch tree and shared favorites are reused. Branches already registered to active or archived workspaces cannot be selected. The Host rechecks the workspace ID, project, path and original branch against its registry and Git HEAD, then uses the desktop safe checkout without forcing or discarding local changes. Workspace identity, path and existing terminals are preserved; all terminals see the changed working tree. Open Another Branch remains a separate operation that opens or creates a linked workspace. Requires `mobileWorkspaceBranchSwitchV1` protocol support, not additional permission.

## Archived Workspaces

Long-press a non-default workspace and choose Archive Workspace. Confirming closes its tabs and terminal sessions without deleting the worktree, branch, files, tags or section. The Host commits archive metadata and saved Tab/Layout cleanup in a single SQLite transaction and retains the ordinary transferred-terminal protections. Open Archived Workspaces from the Host menu to search by workspace, branch, project, path, section or tags. Restore returns an item to the active sidebar; tapping the row restores and opens it. The existing paired-device authorization is sufficient; the `mobileWorkspaceArchiveV1` capability only checks Host protocol compatibility.

## Agent History

After normal device pairing or authenticated Cloud Relay connection, open Agent Dashboard > Agent History. History search and preview use the existing full-control mobile authorization, with no additional device or workspace grants or expiration. All registered workspaces are searched by default; workspace and provider are optional filters. The shared bounded Host index returns up to 100 results per request. Selecting a result directly previews verified user/assistant messages, up to 30 per page and 300 retained on the phone. Exact recovery uses the same authorized connection, matching Profile, verified provider/account/UUID and durable mutation receipt. Explicit confirmation is retained only for starting or opening a terminal, not for searching or previewing. Existing device revocation and native source checks remain in effect. Update both Host and phone for `mobileAgentHistoryGlobalV1`.

## Cloud And Firebase Configuration

The cloud client defaults to `https://api.alera.build/`. Override it for local development with `--dart-define=ALERA_CLOUD_BASE_URL=https://.../`. Tests override the injected API and never call the network.

Android and iOS use the same Firebase app for debug and release. No production Firebase values are stored in this repository. Supply all four values when running or building:

```bash
flutter run \
  --dart-define=ALERA_FIREBASE_API_KEY=... \
  --dart-define=ALERA_FIREBASE_APP_ID=... \
  --dart-define=ALERA_FIREBASE_MESSAGING_SENDER_ID=... \
  --dart-define=ALERA_FIREBASE_PROJECT_ID=...
```

Android may instead use a real `android/app/google-services.json`; the Gradle plugin is applied only when that file exists, so analysis and tests stay buildable before Firebase is provisioned. `android/app/google-services.example.json` documents the expected package `dev.leynier.alera_mobile`. iOS can use the dart defines above; `ios/Runner/GoogleService-Info.example.plist` documents the matching bundle `dev.leynier.aleraMobile`.

The Firebase sender must use notification-plus-data messages. Data keys are `accountId`, `runtimeId`, `eventId`, `eventType`, `category`, optional `workspaceId`, and optional `tabId`. Supported categories are `attention`, `done`, and `terminalExit`; event types describe the specific runtime event within those categories. Android channels are `alera_attention` and `alera_activity`.

iOS background notification mode and the APNs entitlement are present, but real delivery remains unverified until Apple signing is configured and an APNs key is uploaded to Firebase. On Android, a force-stop from system settings prevents FCM delivery until the app is reopened. On iOS, swiping the app away can likewise pause background delivery until the next launch.

## Local Commands

```bash
flutter pub get
flutter analyze
flutter test

# Lightweight protocol/model tests that bypass Flutter's native-asset runner:
dart test test/mobile_workspace_text_preview_test.dart test/mobile_workspace_git_status_test.dart

# Rust runtime Git review regression tests:
cargo test --manifest-path ../rust/Cargo.toml -p alera-cli workspace_git_
```

Regenerate the native launcher icons and splash screens after changing files under `assets/branding/`:

```bash
dart run flutter_launcher_icons -f flutter_launcher_icons.yaml
dart run flutter_native_splash:create --path=flutter_native_splash.yaml
```

## Android Releases

The in-app Android updater checks published `vX.Y.Z-mobile` releases in
`shelizi/alera` by default for this fork, not `leynier/alera`. This avoids
offering upstream APKs with unrelated code and signing keys. A downstream build
can override the owner/repository with
`--dart-define=ALERA_MOBILE_RELEASE_REPOSITORY=owner/repo`. Until this fork
publishes a mobile release with a universal Android APK, the updater offers
nothing.

Run the unified **Cut Release** GitHub Actions workflow to create releases. It detects changes under `mobile/` independently from desktop changes and derives the next patch, minor, or major version from Conventional Commit metadata. Mobile tags use `vX.Y.Z-mobile` for stable releases and `vX.Y.Z-rc.N-mobile` for release candidates, independently from desktop tags. Mobile release notes only include changes that touch `mobile/`, and mobile releases never take the repository's Latest badge (it stays on the desktop release). When mobile changed, the workflow analyzes and tests the app, builds universal and architecture-specific APKs, verifies SHA-256 checksums, creates a draft GitHub Release, uploads and attests every artifact, and publishes only after the complete asset set passes verification. Use its `dry_run` input to preview the release plan without creating builds, commits, tags, or releases.

iOS publishing remains disabled until Apple signing and provisioning are configured; the generated iOS icon and splash resources continue to be maintained in the project.

Release APKs are signed with the stable upload keystore stored in the `ALERA_ANDROID_*` repository secrets (see `docs/release-trust.md`), and the workflow fails if they are missing. Local `flutter build apk --release` without `android/key.properties` falls back to the debug key; such APKs cannot update over release-signed installs.

Pairing payloads come from the runtime profile:

```bash
alera mobile --json enable --bind-host 127.0.0.1 --port 6768
alera mobile --json pairing create --endpoint ws://127.0.0.1:6768
```

The CLI starts or reuses a mobile-capable runtime host for enable and pairing creation so the gateway is accepting WebSocket connections before it returns a pairing payload. Mobile access is opt-in; use `alera mobile --json disable` to stop publishing the gateway and disconnect active mobile clients.

## Remote Access Modes

The gateway has four endpoint modes, selectable from Settings > Mobile Devices in the desktop app (This Device / Tailscale / NetBird / Manual) or persisted through the CLI:

- **This Device (default)**: loopback bind. `ws://` pairing endpoints are accepted only for loopback/local development, and their explicit port must match the local gateway port. Run `alera mobile --json enable --port <port>` first when changing the local gateway port for loopback `ws://` pairing.
- **Tailscale (recommended for remote access)**: run `alera mobile --json enable --tailscale` or pick the Tailscale mode in settings. The runtime verifies Tailscale is installed and running, binds the gateway to this machine's tailnet IPv4 (100.64.0.0/10), and emits pairing offers with `ws://<tailnet-ip>:<port>`. Plaintext `ws://` is acceptable here because traffic between tailnet devices rides Tailscale's WireGuard tunnel; the phone additionally refuses to store credentials when the pairing response's runtime id does not match the offer. The phone must have the Tailscale app installed and be signed in to the same tailnet. Tailscale is detected, never bundled: install it from https://tailscale.com/download on both devices.
- **NetBird**: run `alera mobile --json enable --netbird` or pick NetBird in settings. The runtime reads `netbird status --json`, requires a connected NetBird peer, and supports three address sources: the NetBird IPv4 (`--netbird-endpoint ip`), the peer DNS/FQDN reported by status (`--netbird-endpoint dns`), or the private interface address resolved from the reported interface (normally `wt0`, `--netbird-endpoint interface`). The desktop exposes the same choices and shows the hostname and interface when available. This is supported on Windows, macOS, and Linux, and works with NetBird Cloud and self-hosted management servers. NetBird is detected, never bundled: install and sign in on both devices, and ensure the peer policy permits the gateway port.
- **Manual (advanced)**: publish the gateway yourself through a TLS tunnel or proxy and create the pairing payload with an explicit `wss://<host-or-vpn-name>:<port>` endpoint; that public TLS port can differ from the local gateway port. When the gateway intentionally binds `0.0.0.0`, `pairing create` requires an explicit reachable `--endpoint` because phones cannot connect to a wildcard address.

### Tailscale Troubleshooting

- `tailscale is not installed`: install Tailscale on the desktop, or use the Manual mode with a `wss://` endpoint.
- `tailscale is installed but not running`: run `tailscale up` and sign in, then retry.
- The phone cannot connect on Windows: allow Alera through Windows Firewall for incoming connections on the gateway port (the settings pane shows a hint when the Tailscale mode is active on Windows).
- The phone cannot connect anywhere: confirm the Tailscale app is connected on the phone, that both devices appear in the same tailnet, and that the tailnet's ACLs allow the connection.
- After removing the machine from the tailnet, the gateway may fail to bind its stale tailnet IP on restart; re-run `alera mobile --json enable --tailscale` or switch modes in settings to re-resolve.

### NetBird Troubleshooting

- `netbird is not installed`: install NetBird on the desktop, or use the Manual mode with a `wss://` endpoint.
- `netbird is installed but not connected`: run `netbird up`, sign in to NetBird Cloud or your self-hosted management server, then retry.
- The phone cannot connect: confirm both peers are connected to the same NetBird network and that NetBird access policies allow the gateway port.
- DNS hostname offers require NetBird DNS to be enabled and reachable from the phone; otherwise select the IP or interface address source.
- If the interface option cannot bind, confirm the reported interface exists and has an IPv4 address. NetBird's default interface is `wt0`, but custom interface names are supported when the client reports them.

## Remaining Work

The live transport includes host status, projects, branches, desktop-parity workspace organization and actions, agent status, tab rename, runtime-portable settings, quotas, host tools, terminal streaming, directory browsing and bounded file preview/editing/Git review. Mobile editing currently covers only *existing small UTF-8 text files* with conflict detection; directory moves, large-file/binary rename, delete/recovery, other binary formats and oversized images, syntax highlighting, large-file editing and side-by-side/multi-revision diffs are not implemented. Scoped Stage/Unstage, reviewed staged commits and commit history are available on capable runtimes; Reset and history rewriting remain desktop-only. Non-terminal tab content remains unavailable on mobile. Direct VPN/TLS and cloud relay transports retain separate security and deployment models; an arbitrary direct WebSocket is not independently end-to-end encrypted. Production notification delivery still requires Firebase/APNs provisioning and physical-device testing.
