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
A mounted Classic branch-comparison file surface additionally projects its
pinned comparison's file inventory and completed resident previews for the
exact repository, commit/parent pair and whitespace mode. Pending, evicted
or mismatched entries are excluded, and reading does not promote the LRU.
GPUI uses pinned immutable file-comparison patches and the selected loaded
file in a pinned branch-range comparison. It does not load unselected branch
files, rerun Git, search arbitrary repository files, or represent editable
Diff drafts as the original patch. Inactive/unmounted Classic Diff surfaces,
unloaded previews, conflict tabs, temporary Diff overlays and uncaptured Git
Graph detail views are not new content sources in this phase. The MCP does
not change the Git index, working tree, or HEAD.

### Incremental Terminal search

The shared runtime-feature-gated `rust/alera-core/src/mcp_tab_index.rs`
implements a private, rebuildable in-memory SQLx/SQLite FTS5 trigram index.
The connected Host now owns the Terminal search cache, shared across its
authenticated local MCP callers. A fresh Terminal Tab search first verifies
the caller's live PTY proof and resolves the exact registered Tab, active
workspace and retained session. The cache is keyed by the live PTY instance
and reconciled with its absolute retained output window on each request.

The cache keeps at most eight recently searched sources and at most the
newest 512 KiB of retained raw output per source (4 MiB total raw source
coverage, not a measurement of SQLite's total memory use). Pages are aligned
to absolute 8 KiB boundaries with 2 KiB overlap; changed or newly appended
pages are refreshed, evicted pages are removed, and a replaced PTY gets a
new cache. A single Host request adds at most four pages. PTY capability
revocation drops that handle's Terminal and native dialogue caches immediately;
subsequent authorized Terminal searches also prune absent/replaced sessions.
No extra terminal or conversation file is created.

`alera.search_tabs` tries at most four fresh Terminal index requests per
invocation. An indexed hit is returned only if the response matches the
requested Tab/workspace and the original literal query. A complete indexed
miss avoids the existing raw-page scan. Partial coverage, an incomplete UTF-8
tail, oversized retained history, unavailable FTS or an older Host falls back
to the original bounded backward pager; resumed cursors retain that behavior.
The positive hit need not be the globally newest occurrence. The result
includes `terminalIndexAttempts`, `indexedTerminalPages`, `terminalIndexHits`
and `terminalIndexCompleteMisses` separately from `scannedTerminalPages`.

### Incremental native Agent dialogue search

The existing Agent session search index ranks bounded titles, goals, progress
and milestones; it is not a full native-message index. The new native dialogue
accelerator shares the original exact transcript source resolver, preserving
active workspace, registered Tab, Terminal/conversation identity, provider
UUID, configured account and canonical source verification.

The Host keeps at most four recently used dialogue caches, each covering the
newest 512 KiB of source-file byte offsets. A request reads at most 256 KiB
of JSONL and indexes at most 64 visible user/assistant records via the existing
Claude/Codex parser. Hidden reasoning, tool inputs/results, sidechains and
non-conversational events are excluded. Unfinished JSONL records are retried
after file growth; the scanner never indexes partial records. A warm cache
resumes at its previous scan cursor. A newly verified conversation owner for the
same workspace/Tab retires that Tab's previous cache. A shrink, changed source identity or
same-size metadata revision rebuilds the cache; a growing source may reuse
earlier candidates, but every candidate is independently re-read at its
exact record boundary and parsed again against the verified source. Only
the current visible message is returned. If the file changes during reading
or a cached candidate differs, the accelerator is discarded and the original
pager is used. The accelerator is not an authoritative negative index:
all misses, incomplete coverage and resumed cursors keep the original
bounded backward pager. Neither source paths nor account roots are exposed.

A fresh global search attempts at most two native index requests. Response
diagnostics include `historyIndexAttempts`, `historyIndexHits`,
`indexedHistoryMessages`, `historyIndexReadBytes` and
`historyIndexVerifiedBytes` alongside the existing `scannedHistoryPages`.
The byte counters measure indexing/candidate reads, not the separate
source-resolution proof or the fallback reader. An indexed hit need not be
the globally newest occurrence. No extra persistent transcript database is
created. Persistent disk indexing, broader historical coverage, performance
profiling and complete desktop live end-to-end verification remain pending.

Existing Agent-control tools and their same-workspace restrictions are unchanged.
No implicit focus, message send, PTY write, shell execution, or file modification
occurs when listing, searching or reading tabs.
