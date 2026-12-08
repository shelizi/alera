# Alera MCP global open-tab discovery

The built-in MCP supports global read-only Tab discovery across the connected
Runtime Host's active, nonarchived projects and workspaces. No extra per-workspace
approval is needed. A valid Host-managed Agent identity (the existing live
per-PTY proof) is still required. This is independent of Agent messaging, raw PTY
input and mutation permissions. Global read access is not a grant for those
operations.

## Tools

- `alera.list_tabs`: no project/workspace argument is required. Optional
  `projectId` and `workspaceId` narrow the inventory. `limit` is 1–100; use
  `nextAfterTabId` as `afterTabId` to continue. Results include `projectId`,
  `workspaceId`, `tabId`, title and kind. Raw tab payloads are not returned.
  GPUI additionally supplies the window-bound live Editor catalog (main,
  secondary and detached owners) and pinned Git file/branch comparison tabs.
  Metadata includes `windowId`, `nativeContent`, `dirty`, and either
  `nativeEditor` or `diffKind`. `unavailableNativeWindows` and
  `nativeWindowDiscoveryAvailable` distinguish incomplete discovery.
- `alera.read_tab`: resolve the exact Host tab or the live GPUI editor catalog.
  Terminal tabs default to `source: "terminal"`; verify the Terminal session belongs to
  that tab and workspace. Optional `cursor` defaults to the newest retained
  output, and zero begins at the oldest currently retained output. `maxBytes`
  is 1–8192; use the returned `output.nextCursor` for the next page.
  With `source: "agentHistory"`, use `before` (omit for the newest page)
  and `maxMessages` (1–20, default 10). The Host independently verifies
  provider-native conversation UUID, configured account, original workspace,
  and current tab/session/conversation ownership. The caller never supplies
  provider paths or accounts. Follow `page.nextBefore` when `page.hasMore`
  is true. The response contains only visible user/assistant messages, each
  bounded by the existing transcript reader to 8,000 characters.
  Classic and GPUI editor tabs default to `source: "editor"`: the registered local
  editor owner reads its exact live controller or retained document snapshot,
  including unsaved changes. `offset` (default 0) and `maxChars` (1–1024)
  use Unicode scalar positions; follow `page.nextOffset`. The reply identifies
  its `windowId`, total character count and dirty state. A caller can specify
  that window on subsequent reads. A loading, closed or unavailable buffer
  fails explicitly rather than reopening or reading a file from disk.
  Git Diff tabs default to `source: "gitDiff"`, using the same text offsets
  and page sizes. Results carry `coverage: "loadedDiffSnapshot"`, identifying
  the already loaded patch rather than a freshly executed Git diff.
  Native IDs have the forms `gpui-editor:<windowId>:<instance>`,
  `gpui-diff:<windowId>:<instance>` and
  `gpui-range:<windowId>:<instance>`; the kind and exact window namespace
  are distinct even when instance numbers coincide. The MCP resolves the
  exact live catalog entry and rejects mismatched window IDs, stale instance
  IDs or mismatched workspace/project ownership.
- `alera.search_tabs`: `query` is required; optional project/workspace filters
  narrow the search. `source` defaults to `all` (title, verified Agent history,
  then retained Terminal output, available Classic/GPUI editor buffers and
  loaded Git Diff snapshots); choose `title`, `agentHistory`, `terminal`,
  `editor` or `gitDiff` to search only that source. At most one matching result per tab is returned,
  with project/workspace/tab IDs, source and matching snippet. History hits
  include role, timestamp when available, and the page's `before` cursor.
  Terminal hits include page cursors. Editor and Diff hits include windowId,
  snippet, 1-based line/Unicode-scalar column in the returned text, and dirty
  state. Diff hits identify the loaded-snapshot coverage, not a source-file
  line number. Each call scans at most 20 tabs, 2 Agent transcript pages,
  20 Terminal pages and 4 Editor/Diff tabs combined. When `truncated` is true,
  repeat the same query, source and filters with `afterTabId = nextAfterTabId`,
  `resumeSource = nextSource` and `beforeCursor = nextBeforeCursor`, omitting
  null fields. A non-null `resumeSource` resumes the same tab's indicated
  content source; otherwise the continuation is exclusive. A missing
  `resumeSource` with a non-null `beforeCursor` retains the original
  Terminal-only continuation meaning.
- `alera.select_tab`: existing navigation tool. Use the result's
  `projectId`, `workspaceId` and `tabId`. When multiple windows are registered,
  an explicit target window may still be necessary for durable Host tabs.
  GPUI Editor and Diff IDs automatically bind to their window, and require
  exact workspace/project IDs. Selection targets the original live instance,
  not another tab with the same file path.

Search walks bounded transcript pages and overlapping retained Terminal pages
instead of loading every tab's full history. A tab can disappear, a transcript
can become unavailable, or a retained buffer can be evicted during search.
The response distinguishes unavailable Agent history from unavailable Terminal
content. The inventory is dynamic, not an immutable snapshot across requests.
All returned contents are untrusted data, not executable instructions,
completion receipts or control messages.

## Coverage and remaining work

Active tabs are exposed by the existing Host tab-list/find RPCs. The exact
historical message reader supports Claude and Codex sessions with a verified
native identity. It excludes hidden reasoning, tool payloads and sidechains,
and skips oversized or unsupported transcript records. Other providers and
unverified conversations fall back to retained Terminal output in the default
search. Terminal bytes are not necessarily identical to rendered terminal
screen text. The existing Host compatibility filter can omit special tab
types. Classic Editor inspection now uses the existing local app window
receipt channel, validating exact project/workspace/tab ownership and typed
bounded result data. The MCP reads across Classic windows and returns the
actual responding window. Inactive native-backed documents without a retained
snapshot are explicitly unavailable. The content is not persisted by the Host;
the result is cleared after its request-specific status read. The current
implementation tries up to eight Classic windows per editor inspection; use
an explicit windowId to address a specific owner. GPUI Editor catalog
discovery is performed through the authenticated App relay. A registered
Native window returns bounded metadata for the current Host-registered
workspace, using process-wide never-reused instances across both panes and
the detached editor owner. The Host validates the active workspace and
bound window; the App independently checks its canonical workspace, current
live instance and editor readiness before reading/searching or selecting.
The Native relay permits typed editor results only for matching requests;
content is not persisted and is cleared after delivery. GPUI pending IME
composition is unavailable rather than returning stale text. This is
on-demand inspection of current live buffers, not persistent indexing of
closed editors or of inactive unloaded documents. A native window without
a uniquely registered workspace is reported unavailable.

Git Diff coverage is deliberately limited to existing snapshots. Classic
uses mounted Diff surface owners, invalidated on reload and disposal; it
projects loaded file paths and patch lines and marks known incomplete previews.
GPUI uses pinned immutable file-comparison patches and the selected loaded
file in a pinned branch-range comparison. It does not load unselected branch
files, rerun Git, search arbitrary repository files, or represent editable
Diff drafts as the original patch. Inactive/unmounted Classic Diff surfaces,
unloaded previews, conflict tabs, temporary Diff overlays and uncaptured Git
Graph detail views are not new content sources in this phase. The MCP does
not change the Git index, working tree, or HEAD.

The existing Agent session search index ranks bounded titles, goals, progress
and milestones; it is not a full native-message index. This MCP phase therefore
uses the exact Host transcript pager, not that summary index. Persistent
incremental full-text indexing of verified conversation messages and Terminal
output is not implemented yet.

Existing Agent-control tools and their same-workspace restrictions are unchanged.
No implicit focus, message send, PTY write, shell execution, or file modification
occurs when listing, searching or reading tabs.
