# Alera Web (prototype)

A browser client for a self-hosted Alera server. Sign in with a local account, choose an approved Host, and continue Group Chat or use its terminals, workspaces, files, and Git changes. Group Chat actions follow the Host's paired-device management permissions.

The package lives in `web_app/`, not `web/`: Flutter reserves `web/` at the repository root as the web platform folder of the desktop package.

## What it reuses

- `mobile/` is only imported through `package:alera_mobile/remote_client.dart`, `management_client.dart` and `automation_client.dart`. The first exports the account API, relay encryption, runtime RPC client and theme.
- A browser cannot set `Authorization` on a WebSocket. The relay grant travels as an extra subprotocol, `alera-relay-grant.<grant>`, that the server never echoes. Only mobile-role grants are accepted this way. The private server supports it; the hosted `edge/` Worker does not yet.
- The server sees a browser as a `mobile` device, so it uses the existing approval, revocation and Host allowlist. Its device id starts with `web-`, which is how device lists tell it from a phone.

## Run locally

Build the server, the isolated test Host and the web app, then start the disposable stack. The Host must be built with `isolated-host-conformance`, because a normal Host edits the agent hooks in your real user profile.

```sh
cargo build --locked --manifest-path cloud/Cargo.toml
cargo build --locked --manifest-path rust/Cargo.toml -p alera-cli --features alera-cli/isolated-host-conformance
cd web_app
flutter build web --release --no-web-resources-cdn
node tool/local_stack.mjs start <alera-cloud> <alera> <new-empty-dir>
```

The script prints the address, a generated password and the command that approves a browser. Stop it with Ctrl+C or the printed stop command. The debug Host stores the test login in its runtime directory, and stop signs it out and clears the credential.

### Several Hosts on one computer

Use a private cloud binary with peer support (`GET /v1/runtime/peers`) and trusted debug Host binaries built with `isolated-host-conformance`. You can reuse existing binaries and web assets.

```sh
node tool/local_stack.mjs start <alera-cloud> <alera> <empty-run-dir> 18480 --hosts 2 --web-root <existing-build/web>
node tool/local_stack.mjs restart-host <run-dir> 2
node tool/local_stack.mjs stop <run-dir>
```

`--host-exe 2=<other-isolated-alera>` overrides a numbered Host's binary. Each Host has its own name and Git project under `hosts/<number>/sample-project`, home directory, runtime control file and login. The web and cloud ports are the base and base + 1. Mobile listeners use base + 2 and up. The Host control ports are assigned by the OS. All listeners are on loopback. Each Host enrolls separately in the same disposable account. Restart keeps its runtime identity and login. Stop signs out every Host, closes the web and cloud servers, and removes the multi Host run data. Keep logs outside the run directory and omit the generated password when sharing logs.

For peer dispatch, enable Accept Work From Other Computers on the recipient, select its sample project and a fixture Agent profile, and confirm the matching pairing code on both Hosts. The private cloud approval that the script performs is separate from that pairing. Use fake Agents that run locally and have no external credentials.

This setup can exercise discovery, pairing, dispatch, reports, attachments and reconnection with compatible binaries. It does not represent WAN latency or loss, firewall or NAT behavior, separate machines or OS accounts, different operating systems, or real Agent login and hooks.


### Peer smoke test on Windows

The smoke starts and stops its own two Hosts on an empty run directory. It needs Python 3.11 or later, Node, Git, the isolated Host build, and a private cloud with the peer API. Point it at existing web assets.

```powershell
python web_app/tool/peer_stack_smoke.py --cloud <alera-cloud.exe> --host <isolated-alera.exe> --web-root <build/web> --runs <test-log-directory> --port 18510
```

The smoke uses a fake Codex terminal reader and supplies its report through the local status RPC after it confirms the task was submitted. It observes a partial 20 MiB file before restarting the receiving Host, verifies the resumed file's hash, and revokes permission during a separate transfer. The read and revocation steps pause only the sender of the test stack briefly. If the transfer finishes before the script can interrupt it, that step fails. Use `--legacy-host <isolated-alera.exe>` with a build that supports peer pairing and dispatch and lacks `peerFilesV1` to check the compatibility message and a plain task on the old Host. This optional Host shares the same private cloud during the run.

Each run keeps its own log in the supplied directory. An old cloud logs `SKIP 伺服器太舊`, exits successfully and cleans up the fixture. Check the individual `PASS` lines for the steps actually exercised.

## Build for a server

Tell the build what it is, or Settings shows it as a development version and open pages never learn that there is a newer one. Build from a clean checkout of the commit you name. Run this in `web_app/`, with the version of the release:

```sh
node tool/build_web.mjs 1.33.0
```

It builds the WebAssembly and the JavaScript version into the same folder (`flutter build web --wasm`), takes further arguments of `flutter build web` after the version, and fails when `version.json` has no build time or one of `main.dart.js`, `main.dart.mjs` and `main.dart.wasm` is missing. `node tool/build_web.mjs --check <folder>` checks a folder before or after it is copied to the server. The same build without the script:

```sh
version=1.33.0
built=$(date -u +%Y-%m-%dT%H:%M:%SZ)
flutter build web --release --wasm --no-web-resources-cdn \
  --build-name="$version" --build-number="$built" \
  --dart-define=ALERA_WEB_VERSION="$version" \
  --dart-define=ALERA_WEB_COMMIT="$(git rev-parse HEAD)" \
  --dart-define=ALERA_WEB_BUILD_TIME="$built"
```

```powershell
$version = '1.33.0'
$built = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ', [cultureinfo]::InvariantCulture)
flutter build web --release --wasm --no-web-resources-cdn `
  "--build-name=$version" "--build-number=$built" `
  "--dart-define=ALERA_WEB_VERSION=$version" `
  "--dart-define=ALERA_WEB_COMMIT=$(git rev-parse HEAD)" `
  "--dart-define=ALERA_WEB_BUILD_TIME=$built"
```

| Parameter | Value | Used for |
| --- | --- | --- |
| `ALERA_WEB_VERSION` | Version of the release | Web App Version in Settings |
| `ALERA_WEB_COMMIT` | Full commit id | Commit in Settings, which shows the first 7 characters |
| `ALERA_WEB_BUILD_TIME` | UTC time that ends with `Z` | Build Time in Settings, shown in the time zone of the user |
| `--build-number` | The same text as `ALERA_WEB_BUILD_TIME` | Written to `version.json`, which an open page compares with its own build time |
| `--build-name` | The same text as `ALERA_WEB_VERSION` | Written to `version.json` |

A missing or malformed value is shown as unknown, never guessed. The build time decides whether the server has another build, so going back to an earlier one is noticed too. Without the two matching build times the page says nothing about the server. `version.json` has to be deployed with the other files, and pages from before this feature cannot tell.

## Updates

An open page, also an installed one, reads `version.json` when it opens, when it comes back to the front, after it reconnects to a Host and every 15 minutes while it is visible. When the server cannot be reached nothing happens. When the server has another build, a row above the page says so and offers Update Now, which reloads the page. It asks once more when a reload would lose uploads, attachments or messages that were not confirmed.

A page in the background reloads by itself, unless something is going on: a text field with text, unsent chat text or attachments, an upload, a message being sent or queued, unsaved edits, a commit message, a line typed into a terminal and not sent, or an open dialog or menu. It does so only once for each build, so a server in the middle of a deployment does not make it reload again and again; after that only the row remains. A page that has not started after 45 seconds says that loading is taking longer and offers to reload while it goes on; only a load that failed says so.

The app has no service worker, and the server tells the browser to check every file again (`Cache-Control: no-cache`), so a reload gets the new build. A worker that a much older build registered is removed. Keep `flutter_service_worker.js` deployed, because it is how such a worker removes itself.

## WebAssembly and JavaScript

The loader picks WebAssembly (`skwasm`) in browsers that can run it, and JavaScript (`canvaskit`) in the others. The server needs no `Cross-Origin-Embedder-Policy` for this; `skwasm` then draws on one thread. It must answer `.mjs` files as `text/javascript` and `.wasm` files as `application/wasm`, which `cloud/deploy/private/alera-api.caddy` does.

When the WebAssembly version cannot start, `web/flutter_bootstrap.js` loads the page again with JavaScript and marks the address with `fallback=1`. That happens when a file of it cannot be downloaded, compiled or linked, when it traps before the first frame, or when an uncaught error is followed by 10 seconds without a frame. A slow load is not a failure. The next reload tries WebAssembly again. A page that already runs JavaScript is never reloaded for a failure.

Add `?renderer=canvaskit` to the address to keep one browser on JavaScript, also after reloads and new visits, and `?renderer=auto` to undo it. An installed app has no address bar: open the address once in the browser the app was installed from.

## Deploy

The private cloud's own proxy can serve `build/web` over HTTPS from the same origin as the API. Enable it with the [optional browser deployment](../cloud/deploy/private/README.md#browser-client-optional). `node tool/check_gateway.mjs <caddy>` checks the real gateway configuration on loopback, without containers.

## What it can do

- The window is arranged like the desktop app: a rail, the projects sidebar with sections, tags, pins and nested workspaces, tabs, a side panel and a status bar. Widths, collapsed sides and the order of tabs are kept in this browser; how the sidebar is sorted and grouped is shared with the Host.
- On a phone, or in a window narrower than 600 pixels, it shows one thing at a time: the projects, quotas and branch are in a drawer at the left, files and changes in one at the right. Chats, Workspace, Agents and Quotas are along the bottom, in the order of the phone app, and Automations is under More Actions, together with the archived workspaces, the details of the Host and its name. Renaming a Host here renames it for the whole account; what the Host or server cannot do is left out. While a workspace is selected, Files and Git at the top of every page except Chats open the drawer at the right. The browser's back button first puts the keyboard away, then closes an open drawer, then goes back one step to the page that led to the present one, and only then to the list of Hosts; a page chosen along the bottom is no such step. A file that a message of the group chat names opens in the Workspace page at its line, and back returns to the same place in the chat. Split panes are shown as one, with the tabs of all of them. On a touch device, hold a row or a tab where a mouse would right-click, and use the keys below a terminal for what the keyboard of a phone lacks. A tap on the terminal shows that keyboard.
- The five terminals left last, over all workspaces, keep their screen, so coming back shows it at once and then brings it up to date. Meanwhile the Host sends nothing for them and the desktop has its own size again. On a phone the same happens to the terminal in sight two seconds after leaving the Workspace page.
- Split the middle into up to four panes from a menu, a shortcut or by dropping a tab at the side of a pane. Every pane has its own tabs, which can be dragged to another place or pane.
- Reload the page and go on: the page, workspace, tabs, splits, open chats, open folders, unsaved edits, the commit message and unsent chat text come back. This is kept per browser tab and goes away when the tab is closed or you sign out.
- A file opened from a side panel takes the place of the last one, whose title is in italics, until it is edited, double-clicked in the tab strip or kept with Keep Open.
- Use the desktop's keyboard shortcuts, the command palette and Quick Open. Where a browser keeps a key for itself, such as Ctrl+T or Ctrl+W, the shortcut uses Ctrl+Alt instead. Open Settings lists them.
- Find projects and workspaces in the same sidebar as on the desktop: the same groups, order, icons and menus. Grouping, sorting, filters and the manual order are shared through the Host. Which Agent lists are open is kept in the browser, and an open Not Active or Archived group until the tab is closed.
- Right-click projects, workspaces, tabs, files and changes for their actions.
- See every Agent of the Host in one list. What has been read is shared with the desktop and the phone.
- Chat with Bots from the sidebar, rename and pin them, manage their schedules, and open the group chat from the rail, as far as the Management Agent settings on the desktop allow paired devices to.
- With full management access and a compatible Host, use Group Chat to answer question cards, review reports, and dispatch or follow up on work on an approved peer computer. See [peer access](../docs/peer-access.md#phones).
- The group chat is pinned before the tabs of the workspace, as on the desktop, and counts new messages or Agents that wait for you. Other chats are chosen in the list beside it. `Ctrl+Alt+M` opens the group chat and leaves it again. Files of messages open in tabs beside it and can be downloaded; a reload does not bring them back.
- Paste files or a picture into a message or drop them on the page while a chat is open. Drag a project, workspace or Agent from the sidebar into the message of the group chat to choose what it is about or who gets it. Any other path that is dropped there is written into the message. In the chat of a Bot whose worktree was chosen with Choose Worktree, `@` finds its files.
- Global Agents, in the rail at the far left, lists every Agent (Needs You first, then Working, then Finished) and supports multi-select filtering by Agent type. Supported terminal tabs also expose a model and effort quick menu.
- List, run, pause, edit and add automations.
- Get a system notification when an Agent waits for you or finishes while you look elsewhere. Both are off until you turn them on in Settings. The number of Agents that want attention is in the page title and on the icon of the installed app. Both only work while the page is open and connected to the Host, and only for that Host.
- See the version, commit and build time of the open page and the version of the Host under Version in Settings, and whether the server has another build.
- Learn of a newer build of the page and switch to it, by itself while the page is in the background and nothing is going on. See "Updates".
- Install it from the browser's menu to open it in a window of its own. It needs the network and has no offline mode.
- Open terminals and start the Agents installed on the Host. The sidebar shows an icon for each Agent and what it is doing.
- Drag a file or folder from Explorer, a search result, a change or a workspace into a terminal to type its path. Files of the open workspace are typed relative to it.
- Attach files to a prompt: choose, drop or paste them in a terminal. They are uploaded to the Host and their paths are typed, without Enter. The Host accepts up to 32 MiB per file, 128 MiB together, and removes an upload after a day.
- Search files by name or content, and edit text files with line numbers, find and replace, go to line, comments, indentation and moving lines. Markdown has a preview. A content match opens the file at its line. A save is refused when the file changed on the Host, until you choose to overwrite it. Line breaks and a byte order mark are kept.
- Create, upload, copy, move, rename and delete files and folders, and look at pictures and PDF files. Unsaved edits follow a rename. Deleted items can be restored from Recently Deleted.
- Stage, unstage and discard files, folders or everything, as a list or a tree, and commit, fetch, pull, push or do two of these with one button. The commits are below the changes in the same panel, and Open Commit Graph shows them in a tab, as does the history of a file. The tab can be split, moved and closed like any other, and opening it again goes to the one that is open. The graph starts at the commit that is checked out and shows all branches, the favorites or a single one, with or without the names and lanes of branches that are merged into one of your choice. A click on a commit opens everything it changed in a tab, and Compare Branches does the same for what a branch changed since it separated from another one. All of this is still there after a reload. A commit is refused when other files were staged in the meantime.
- Compare both versions beside each other or in one column, with the changed words marked. Move from difference to difference, show the whole file, wrap lines and ignore white space.
- Stash changes to tracked files and bring them back. Add an untracked file to `.gitignore`.
- Merge a branch, or rebase onto one. A merge with conflicts is finished or aborted in Source Control; a rebase with conflicts is undone.
- Switch, create, rename, pull, push and delete branches from the branch name at the bottom right, keep favorites, and check out a remote one. Only merged branches can be deleted. In a repository with many branches the list opens with their names at once, and the actions that need more follow when the Host has compared the branches.
- Read the changes of each commit and the history of one file, and create a branch or tag at a commit, cherry-pick, revert or reset to it. Show Blame above a file names the commit of each line.
- Click the number of a changed line to stage or unstage only that change or that line.
- Read the changes and the comments of a pull request, answer them, and open it on its website.
- Go to a definition, an implementation or the references of a symbol with F12, Ctrl+F12 and Shift+F12.
- Go back and forward between workspaces with Ctrl+Alt+[ and Ctrl+Alt+], and paste a whole path into Quick Open, also with a line, to open that file in its workspace.
- Search earlier Claude and Codex sessions from All Agents and go on with one in a new terminal.
- See what is left of the Agent quotas in the status bar, and pin the accounts you want there.
- Use it in English, Traditional Chinese, Simplified Chinese or Japanese. It follows the browser until you choose a language in Settings.
- Add projects, by a folder on the Host or by cloning, and create, rename, archive, remove and restore workspaces. Removing one is refused while it has uncommitted changes. It keeps the branch unless the user also ticks the local branch, which needs a Host with `workspaceRemovalBranchChoiceV1`; commits that are nowhere else need a second confirmation.
- Changes made on the Host appear on their own.

## Managing devices

Only an approved desktop approves devices: Alera on the desktop asks about each new one, and lists them in Settings > Account > Devices. The first desktop of an account is approved on its own. While a browser waits, its host page checks again every few seconds. An approved browser can rename, turn off and remove the devices of its own account under Manage Devices. A password alone is not enough: the server also asks the browser to prove that it holds its approved key, once per change (`/v1/devices` in `cloud/src/relay/devices.rs`). Hosts can be turned off but not removed, because removal is permanent for a device id and a Host keeps its id. A removed browser signs in again as a new device.

## Security limits

- The session and the open page are in the tab's session storage: reloading keeps them, closing the tab ends it, and script on the same origin could read it. A duplicated tab signs in again, because two tabs sharing one rotating refresh token would have it revoked.
- Remember This Device keeps both in local storage instead, until you sign out, 30 days pass without a visit or a year passes after signing in. Anyone who can use this browser profile can then open the Hosts, so it is off by default. Signing out, or removing the browser under Manage Devices, ends it. One tab at a time uses the remembered session; a second one asks for the password.
- What a reload brings back, including unsaved text of files and messages, is in the tab's session storage too.
- Notifications name the Agent, workspace and project, never prompts or answers.
- The browser generates the device key itself (X25519 in WebCrypto) and keeps it in IndexedDB without ever revealing it. Script on the same origin could use the key while the page is open, but not copy it: tokens taken from session storage do not open a Host elsewhere. This needs HTTPS or loopback and Chrome 133, Firefox 130, Safari 17 or later. Clearing the site data makes a new device that needs approval.
- Someone who only knows the password can sign in as a new device, which reaches nothing until it is approved: no Hosts, no device list and no synchronized configuration. There is no other second factor, and an approved browser needs only the password. Keep the server behind a VPN or an IP allowlist.
- Configure the TLS proxy not to log `Sec-WebSocket-Protocol`. Private grants are single use and expire after 120 seconds.
- `tool/serve_web.mjs` is for loopback only. See Deploy for a real server.

## Languages

The English text is the source and the key. Wrap it with `Tr('...')` or `context.tr('...', {...})` and add its translations to `lib/src/app/localization/web_strings_*.dart`; words shared with the Bots pages come from `alera_management_ui`. `test/web_strings_test.dart` fails for a label without translations.

## Fonts

The app loads its fonts itself (`lib/src/app/fonts/web_fonts.dart`). Flutter would ask for every font of every package once before the first frame, about 7 MB, and draw boxes for the ones that did not arrive. Here the page starts with the icons and Inter, waits at most six seconds for them, and asks again for whatever is missing until it is there. `web/assets/FontManifest.json` is empty so that Flutter leaves them alone; it replaces the generated one in a release build.

The files in `assets/fonts/` only hold what is drawn. After using another Lucide icon, run `tool/subset_fonts.py`; `test/web_fonts_test.dart` fails until then.

Terminals on a touch device use Iosevka Term instead of JetBrains Mono. Its letters are half an em wide, so a Chinese character fills exactly two columns without gaps, and a phone fits about a fifth more columns. Its letters, digits and punctuation are also part of the program, so a terminal keeps its columns while no font arrives.

## Known gaps

- Two tabs of one browser share a device id, so opening the same Host in the second replaces the first.
- A browser needs an approved desktop of the same account. Phones do not show their key fingerprint yet, so approving one relies on recognizing the sign-in.
- Flutter downloads fallback glyphs, including Chinese and what `tool/subset_fonts.py` leaves out, from `fonts.gstatic.com`.
- Files over 256 KiB, files that are not UTF-8 and files that mix line breaks are read-only. The browser asks before a reload or close with unsaved edits, because it cannot tell the two apart: a reload brings them back, closing the tab does not. A few megabytes of edits are too much to bring back.
- Code is highlighted on the page's own thread, so opening a file near the 64 KiB highlighting limit can pause it briefly.
- Content search lists at most 500 lines, and the history ends at 1000 commits. Branches that separated further back than that cannot be compared. With hundreds of branches a Host older than version 1.2.1 can take longer than a request may last to open a commit that the checked out branch does not contain. A commit or comparison lists its first 200 files, and a renamed file appears as a deleted and an added one.
- Conflicts are resolved in the file editor or a terminal; there is no view that compares both sides. Amending a commit needs a terminal or another Alera app.
- A file is moved under its own name, so moving and renaming it takes two steps. An upload is limited to 64 MiB per file and never replaces a file.
- Scroll positions, the undo history, files attached to an unsent message and searches in the side panel are not kept across a reload.
- The editor has no completion. Going to a definition needs a file under 256 KiB and a language server that was approved for the workspace on the Host. Without one the button is not shown. A diff cannot be edited in place; Open File leads to the editor.
- Source Control lists up to 5000 changed files with a Host from version 1.1.1, and 200 with an older one.
- Pull requests cannot be approved, merged or given a new comment on a line here.
- Accounts, credentials, updates and the other settings of the desktop app can only be changed there. Bots and the group chat stay locked until the desktop allows paired devices to use them.
- Renaming and deleting are refused for a file over 64 MiB and for a folder with more than 4096 entries, and a rename cannot change only upper and lower case. The Host keeps at most 64 deleted items per workspace, 1 GiB together, and restoring is the only way to free that space here.
- Hosts older than this change disconnect a browser that opens a terminal with a long history. Update the Host together with the web app.
