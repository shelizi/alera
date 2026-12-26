# Alera Web (prototype)

A browser client for a self-hosted Alera private cloud. Sign in with a local account, pick one of your Hosts, and work in a desktop-style layout: terminals and Agents, files, Git changes and workspaces.

The package lives in `web_app/`, not `web/`: Flutter reserves `web/` at the repository root as the web platform folder of the desktop package.

## What it reuses

- `package:alera_mobile/remote_client.dart` is the only library imported from `mobile/`. It exports the account API, relay encryption, runtime RPC client and theme.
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

The script prints the address, a generated password and the command that approves a browser. Stop it with Ctrl+C or the printed stop command, which signs the Host out and removes its credential from the system keyring.

## Deploy

The private cloud's own proxy can serve `build/web` over HTTPS from the same origin as the API. It is an opt-in Compose file, described under "Browser client" in `cloud/deploy/private/README.md`. `node tool/check_gateway.mjs <caddy>` checks the real gateway configuration on loopback, without containers.

## What it can do

- The window is arranged like the desktop app: a rail, the projects sidebar with sections, tags, pins and nested workspaces, tabs, a side panel and a status bar. Widths, collapsed sides and the order of tabs are kept in this browser; how the sidebar is sorted and grouped is shared with the Host.
- Split the middle into up to four panes from a menu, a shortcut or by dropping a tab at the side of a pane. Splits last until the page is reloaded.
- Use the desktop's keyboard shortcuts, the command palette and Quick Open. Where a browser keeps a key for itself, such as Ctrl+T or Ctrl+W, the shortcut uses Ctrl+Alt instead. Open Settings lists them.
- Right-click projects, workspaces, tabs, files and changes for their actions.
- See every Agent of the Host in one list. What has been read is shared with the desktop and the phone.
- Chat with Bots, manage their schedules, and use the group chat, as far as the Management Agent settings on the desktop allow paired devices to.
- Open terminals and start the Agents installed on the Host. The sidebar shows what each Agent is doing.
- Attach files to a prompt: choose, drop or paste them in a terminal. They are uploaded to the Host and their paths are typed, without Enter. The Host accepts up to 32 MiB per file, 128 MiB together, and removes an upload after a day.
- Search files by name or content, and read and edit text files. A content match opens the file at its line. A save is refused when the file changed on the Host, until you choose to overwrite it. Line breaks and a byte order mark are kept.
- Create, upload, copy, move, rename and delete files and folders, and look at pictures. Unsaved edits follow a rename. Deleted items can be restored from Recently Deleted.
- Stage, unstage, discard, commit, fetch, pull and push. A commit is refused when other files were staged in the meantime.
- Stash changes to tracked files and bring them back. Add an untracked file to `.gitignore`.
- Merge a branch, or rebase onto one. A merge with conflicts is finished or aborted in Source Control; a rebase with conflicts is undone.
- Switch, create, rename and delete branches, and check out a remote one. Only merged branches can be deleted.
- Read the commit graph of this branch or of all branches, the changes of each commit, and the history of one file. Open pull requests on their website.
- Add projects, by a folder on the Host or by cloning, and create, rename, archive, remove and restore workspaces.
- Changes made on the Host appear on their own.

## Managing devices

Only an approved desktop approves devices: Alera on the desktop asks about each new one, and lists them in Settings > Account > Devices. The first desktop of an account is approved on its own. While a browser waits, its host page checks again every few seconds. An approved browser can rename, turn off and remove the devices of its own account under Manage Devices. A password alone is not enough: the server also asks the browser to prove that it holds its approved key, once per change (`/v1/devices` in `cloud/src/relay/devices.rs`). Hosts can be turned off but not removed, because removal is permanent for a device id and a Host keeps its id. A removed browser signs in again as a new device.

## Security limits

- The session and the open page are in the tab's session storage: reloading keeps them, closing the tab ends it, and script on the same origin could read it. A duplicated tab signs in again, because two tabs sharing one rotating refresh token would have it revoked.
- The browser generates the device key itself (X25519 in WebCrypto) and keeps it in IndexedDB without ever revealing it. Script on the same origin could use the key while the page is open, but not copy it: tokens taken from session storage do not open a Host elsewhere. This needs HTTPS or loopback and Chrome 133, Firefox 130, Safari 17 or later. Clearing the site data makes a new device that needs approval.
- Someone who only knows the password can sign in as a new device, which reaches nothing until it is approved: no Hosts, no device list and no synchronized configuration. There is no other second factor, and an approved browser needs only the password. Keep the server behind a VPN or an IP allowlist.
- Configure the TLS proxy not to log `Sec-WebSocket-Protocol`. Private grants are single use and expire after 120 seconds.
- `tool/serve_web.mjs` is for loopback only. See Deploy for a real server.

## Known gaps

- Two tabs of one browser share a device id, so opening the same Host in the second replaces the first.
- A browser needs an approved desktop of the same account. Phones do not show their key fingerprint yet, so approving one relies on recognizing the sign-in.
- Flutter downloads fallback glyphs, including Chinese, from `fonts.gstatic.com`.
- Files over 256 KiB, files that are not UTF-8 and files that mix line breaks are read-only. Unsaved edits are lost on reload; the browser asks first.
- Code is highlighted on the page's own thread, so opening a file near the 64 KiB highlighting limit can pause it briefly.
- Content search lists at most 500 lines, and the history ends at 1000 commits.
- Conflicts are resolved in the file editor or a terminal; there is no view that compares both sides. Cherry-pick, revert, reset, tags and blame need a terminal or another Alera app.
- A file is moved under its own name, so moving and renaming it takes two steps. An upload is limited to 64 MiB per file and never replaces a file.
- Pull requests cannot be reviewed or merged here.
- Accounts, credentials, updates and the other settings of the desktop app can only be changed there. Bots and the group chat stay locked until the desktop allows paired devices to use them.
- Renaming and deleting are refused for a file over 64 MiB and for a folder with more than 4096 entries, and a rename cannot change only upper and lower case. The Host keeps at most 64 deleted items per workspace, 1 GiB together, and restoring is the only way to free that space here.
- Hosts older than this change disconnect a browser that opens a terminal with a long history. Update the Host together with the web app.
