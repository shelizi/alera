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
  that window on subsequent reads. Loading, closed or dirty-but-unreadable
  buffers fail explicitly. If all inspected Classic owners confirm that the
  exact registered Tab is unmounted, a bounded read-only disk or scratch
  fallback may be used (see coverage below); no editor is opened or saved.
  Git Diff tabs default to `source: "gitDiff"`, using the same text offsets
  and page sizes. Results distinguish loaded Diff snapshots from bounded
  queries of the exact registered unmounted Classic comparison; neither
  coverage is an unrestricted repository search.
  Native IDs have the forms `gpui-editor:<windowId>:<instance>`,
  `gpui-diff:<windowId>:<instance>` and
  `gpui-range:<windowId>:<instance>`; the kind and exact window namespace
  are distinct even when instance numbers coincide. The MCP resolves the
  exact live catalog entry and rejects mismatched window IDs, stale instance
  IDs or mismatched workspace/project ownership.
- `alera.search_tabs`: `query` is required; optional project/workspace filters
  narrow the search. `source` defaults to `all` (title, verified Agent history,
  then retained Terminal output, available Classic/GPUI editor buffers and
  Git Diff, Markdown, PDF and Git History snapshots, including supported
  bounded queries for exact unmounted Classic Tabs); choose `title`,
  `agentHistory`, `terminal`, `editor`, `gitDiff`, `markdown`, `pdf` or
  `gitHistory` to search only that source. At most one matching result per tab is returned,
  with project/workspace/tab IDs, source and matching snippet. History hits
  include role, timestamp when available, and the page's `before` cursor.
  Terminal hits include page cursors. Editor and Diff hits include windowId,
  snippet, 1-based line/Unicode-scalar column in the returned text, and dirty
  state. Diff hits identify their loaded or queried coverage; line numbers
  are local to the returned patch projection, not the source file. Each call scans at most 20 tabs, 2 Agent transcript pages,
  20 Terminal pages and 4 Editor/Diff tabs combined. When `truncated` is true,
  repeat the same query, source and filters with `afterTabId = nextAfterTabId`,
  `resumeSource = nextSource`, `beforeCursor = nextBeforeCursor` and
  `pdfCursor = nextPdfCursor`, `gitCursor = nextGitCursor` and
  `gitDiffCursor = nextGitDiffCursor`, omitting null fields. A non-null `resumeSource` resumes the same tab's indicated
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
actual responding window. Classic Editor probes distinguish mounted/retained
buffers, dirty-but-unreadable or loading owners, and clean unmounted sources.
The unique dirty buffer takes precedence over clean copies across verified
Classic windows. Multiple dirty owners or disagreeing clean results require
an explicit `windowId`; unavailable owners prevent a blind disk fallback.
If every inspected owner is absent, the exact registered Editor can use a
bounded read-only source fallback. It uses the existing workspace resolver,
saved encoding selection and current tab size. A previously explicitly opened
external file is restricted to its registered file identity, not arbitrary
siblings. Scratch tabs recover their exact durable draft (nonempty recovery
is dirty); failed, oversized and dirty-but-unretained buffers are unavailable.
Fallback is limited to 4 MiB source bytes and 2 Mi UTF-16 display units,
rechecking canonical path, metadata, Tab identity, settings and registry
observation epoch. No document/session, focus, save, write or navigation is
created. Results identify `liveOrRetainedEditorBuffer`, `unmountedEditorSource`
or `recoveredUntitledDraft`; a native GPUI live buffer retains `liveEditorBuffer`.
Office binary preview and merman presentation sources are not text fallback.
The content is not persisted by the Host;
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

Mounted Git Diff coverage is deliberately limited to existing snapshots. Classic
uses mounted Diff surface owners, invalidated on reload and disposal; it
projects loaded file paths and patch lines and marks known incomplete previews.
A mounted Classic branch-comparison file surface additionally projects its
pinned comparison's file inventory and completed resident previews for the
exact repository, commit/parent pair and whitespace mode. Pending, evicted
or mismatched entries are excluded, and reading does not promote the LRU.
GPUI uses pinned immutable file-comparison patches. A pinned branch-range
comparison projects its current selected patch, all resident immutable file
previews from the exact comparison snapshot and workspace generation, and its
compared-file inventory (names/status only when the patch is not resident).
The selected ready preview takes precedence over its cached version. The
projection is bounded to the existing editor byte limit and labels omitted
previews or an exhausted size budget. Inspecting it does not change LRU order,
load unselected branch patches, rerun Git, search arbitrary repository files,
or represent editable Diff drafts as the original patch. Temporary Diff overlays
and uncaptured Git Graph detail views are not new content sources in this phase.
An exact registered unmounted Classic Git Diff Tab may instead use the explicit
read-only query fallback (`coverage=queriedGitDiffSnapshot`) after confirming
absent mounted owners. The query uses the canonical worktree root and the Tab's
persisted source, file/rename paths, change area, full revision IDs and current
whitespace preference. For `read_tab`, working-tree all-file queries inspect the first 16
changed paths and mark remaining files as omitted; unsupported change-path
enumerations are unavailable. Pinned branch comparisons require the same exact
base/head SHA pair and return the inventory plus at most four patch previews
for `read_tab`. For `search_tabs`, the unmounted fallback instead walks the
exact comparison's sorted file inventory, up to eight file units per batch
and 16,384 files per comparison. Follow `nextGitDiffCursor` with
`gitDiffCursor=nextGitDiffCursor`, `resumeSource=gitDiff`, and the returned
`afterTabId`, keeping query and filters unchanged. Matches return repository-
relative `filePath`, `fileNumber`, `fileCount`, and patch-projection-local
line/column. `scannedGitDiffFiles` counts this response's inspected units;
`incompleteGitDiffFiles` includes incomplete files from previous batches of
the resumed comparison. Do not sum that cumulative count across batches.
Binary, gitlink, oversized, missing expected normal-mode patches and truncated
previews count as incomplete. A final miss with nonzero incomplete count does
not establish absence in all original patch text. The fixed SHA pair and
inventory fingerprint are rechecked on continuation. Live working-tree and
file-revision queries additionally verify the leading patch, previous boundary,
and current batch again; older previously visited files are not frozen, so
restart after changes. The cursor binds the incomplete count to its boundary
fingerprint. Mounted Classic/GPUI search retains loaded snapshot semantics.
Mounted branch comparison parents block fallback even before a child patch
exists. A query is a fresh bounded snapshot, not a stable historical view or
unsaved editor text; callers must not interpret a miss as an exhaustive Git
search. No checkout, fetch, write or cache mutation is performed. GPUI pinned
three-way conflict comparisons use the distinct window-bound
`gpui-conflict:` identity, `diffKind=gitConflictCompare` and
`coverage=loadedConflictSnapshot`. The read-only projection contains the
loaded Base/Ours/Theirs display lines (not byte-identical blobs), distinguishes
absent and empty stages, ignores folded display gaps, and rejects oversized
projections rather than returning a misleading complete result. Only complete
pinned comparisons in the current workspace generation are discoverable.
Selection uses the existing guarded mixed-pane Tab activation. No merge,
resolution, index operation, or additional Git read is performed.
GPUI immutable
Git Original tabs (HEAD, index, or already opened committed/merge-base blobs)
are catalogued by a distinct window-bound `gpui-original:` identity with
`diffKind=gitOriginal` and `coverage=loadedOriginalSnapshot`. They use
`source=gitDiff` for read/search, but return the original text, not a
patch, with `dirty=false`. Reading an inactive original does not focus it,
read Git or open a file. Selecting it explicitly uses the existing terminal
handoff guard and exact open instance. Closed/reset original instances are
not reused. Classic original-only surfaces are not yet included in this
extension. The MCP does not change the Git index, working tree, or HEAD.

### Classic Markdown Viewer

Classic mounted Markdown Viewer tabs expose the already rendered Markdown
source as `source=markdown`, with `coverage=loadedMarkdownSource`. The
original Markdown syntax, not rendered HTML or resolved linked media, is
returned through the existing Unicode-scalar text paging/search receipt.
The result's dirty flag follows the preview's displayed unsaved editor
content. No additional filesystem read, link fetch, media extraction or
selection is performed. During loading/error, a pending debounced editor
update, a workspace/file/Tab rebind, duplicate ownership or disposal, the
snapshot is unavailable. Registration is keyed by exact workspace, Tab,
kind, workspace path and file path. Explicit selection uses the existing
Classic Tab navigation. If no mounted owner is found, the MCP can request
an explicit read-only fallback for the exact registered, active Markdown Tab.
The fallback uses a unique ready dirty editor buffer for the registered file
(`coverage=unmountedMarkdownDirtyBuffer`), or the current canonical
workspace file (`coverage=unmountedMarkdownFile`). It rejects ambiguous or
unavailable dirty buffers, mounting/rebinding/closure during inspection,
out-of-workspace files, changed path/size/mtime and newly dirty editors.
Disk reads are bounded to 4 MiB and returned source to 2 MiB UTF-16 code units;
no rendering, media/link fetching, saving or focus changes occur. An
unready mounted preview does not authorize fallback. Across windows the
MCP first confirms absent owners, and rejects ambiguous unsaved sources or
inconsistent disk results. These fallback snapshots are current on each
request, not a stable previously rendered view. The bounded text inspection
budget and continuation also apply to Markdown.

### Classic PDF Viewer

A mounted ready PDF Viewer exposes `source=pdf`. For `read_tab`,
`coverage=boundedOpenedPdfText` identifies a bounded prefix of plain text
from the existing viewer-owned PdfDocument; no additional document
open, arbitrary filesystem read, OCR, navigation or highlight mutation is
performed. Concurrent requests share the extraction, completed text is
cached by exact document identity, and workspace/file/Tab reload or disposal
invalidates the cache. A deferred receipt revalidates its owning registration
and the shell's current workspace/Tab identity after extraction.
The projection contains page markers and an explicit covered-page count.
It covers at most the first 128 pages or 2 Mi UTF-16 code units, whichever
is smaller; entire pages that do not fit are omitted with a limit marker.
Unavailable pages or failed extraction do not become cached negative
results. Scanned images have no extractable text without OCR.
A not-ready mounted PDF remains unavailable rather than falling back.

For `search_tabs`, PDF searching uses `coverage=openedPdfPageText` and
walks successive page batches of up to 16 pages with a soft time and text
budget. It returns the first matching page, its page-local line and column,
and the document page count. A partial miss provides `nextPdfCursor`,
`nextSource=pdf` and `nextAfterTabId`; pass them back as described above
with the same query and filters. `scannedPdfPages` counts pages searched
in the current response; `unavailablePdfTabs` identifies unavailable
PDF searches rather than certifying a miss. The continuation is bound to
the registered viewer's open document revision and advances only over
successfully inspected pages. A closed/reloaded document or failed page
invalidates the continuation rather than skipping pages. A single page
exceeding the text inspection limit is unavailable rather than a false
negative. Searches match within individual pages, not across page breaks.
No OCR, file reopening, focus change, or highlight mutation is performed
for mounted viewers.

When registered Classic windows confirm that a PDF Tab has no mounted
owner, the explicit unmounted fallback opens an immutable byte snapshot
of the exact canonical workspace file (maximum 64 MiB). It extracts the
same bounded read prefix (`coverage=boundedUnmountedPdfText`) or successive
search page batches (`coverage=unmountedPdfPageText`). The decoder is disposed
after each request, and no new Tab, renderer, file change, password prompt,
or persistent native document is created. File path, size, mtime, open Tab
identity and absent mounted owner are revalidated after asynchronous work.
The search revision additionally includes the byte digest, query, window,
workspace and Tab creation identity. A replacement with the same length
and mtime cannot reuse the previous cursor. Each continuation rereads the
bounded file snapshot; larger, unreadable and encrypted files without an
empty password remain unavailable. A newly mounted viewer or changed
document requires restarting the search. Text search still does not use OCR.

### Classic Git History

A mounted Git History tab exposes `source=gitHistory` with
`coverage=loadedGitHistoryRows`. The snapshot projects its current loaded
and filtered graph rows, including commit ID, parent IDs, subject, full
loaded message, author, timestamp and visible refs. Duplicate commit IDs
and synthetic incoming/outgoing rows are excluded. Author email is not
projected. No additional Git history query, comparison, checkout or selection
is performed. It is bounded to 2 Mi UTF-16 code units, with whole commit
records and explicit omitted/unloaded history markers. The current workspace,
Tab, repository root and optional history-file scope must match the mounted
owner. A mounted reload is unavailable; changing repository/file scope
recreates the History surface. Explicit selection uses normal Tab navigation.
An exact registered unmounted Classic History Tab may query up to 200 commits
using its persisted repository, branch/ref, favorite branches and file scope
(`coverage=queriedGitHistoryRows`). Empty favorites never expand to all refs.
Merged branch names are filtered by ancestry (at most 32 candidate refs), but
actual parent IDs are retained rather than reproducing collapsed visual lanes.
The canonical repository root must match the selected workspace or nested
repository, and ownership, selection and preferences are rechecked after
asynchronous work. No persistent history cache or mutation is created.
Search diagnostics report `gitHistoryCoverage=loadedFilteredOrBoundedQueriedRows`
even when there are no hits.

For an unmounted Classic Git History search, the MCP instead inspects up to
32 whole commit records per batch. A miss with additional history returns
`nextGitCursor`; repeat with `gitCursor=nextGitCursor`, `resumeSource=gitHistory`,
`afterTabId=nextAfterTabId`, and the unchanged query/filters. Results include
`scannedGitCommits`, and a match includes `commitId`, `commitNumber` and the
commit-local projected line/column. The continuation verifies the query,
window, persisted Tab identity, canonical repository, leading page fingerprint,
and previous commit boundary. Rejected/oversized records are unavailable, not
misses; the bounded live walk stops at 16,384 commits. A changed or mounted
Tab requires restarting. This is a live scan, not an immutable Git ref
transaction: changes outside the checked leading page and boundary may not
be detected, so restart after repository/ref updates. The mounted History
and native Graph still expose their loaded rows only; `read_tab` keeps its
bounded snapshot behavior.

### GPUI Git Graph

The real central Git Graph Tab is exposed through its own window-bound
`gpui-history:` instance, `kind=gitHistory`, `source=gitHistory` and
`coverage=loadedGitHistoryRows`. Closing the central Tab retires the ID
even if its sidebar data remains loaded; reopening or restoring after a
workspace switch creates a new instance. The existing workbench layout
identity stays unchanged. Read/search use the completed prepared viewport
projection for the exact workspace generation, history request, repository
perspective and current filter. Pending filters, stale/refreshing/error
snapshots and unverified repositories are unavailable. No Git query,
topology rebuild, filter update, navigation or additional history paging
is performed. Whole loaded commit rows are projected with SHA, subject,
parents, author, Unix timestamp and displayed labels, excluding synthetic
tracking boundaries and hidden labels. The existing background history
loader retains full UTF-8 commit messages, sharing them across prepared
rows without an additional Git query. Whole messages are retained up to
256 KiB each and 8 MiB per history snapshot; unavailable or oversized
messages are explicitly marked. A 2 MiB UTF-8 projection bound and explicit omitted/unloaded
markers apply. Explicit selection uses the existing guarded mixed-pane
activation of the exact open Graph Tab. A sidebar-only history is not a Tab.

MCP `open_git_graph` now opens the same central mixed-pane Graph as manual
navigation, retaining the requested perspective instead of merely opening the
legacy sidebar. It acknowledges success only after the requested snapshot
has loaded and the exact central Tab is active. MCP `compare_branches` opens
the actual pinned branch-range Tab, resolves the authorized refs and canonical
repository scope on the worker, and installs the immutable merge-base-to-head
file inventory before acknowledging. Individual file previews use the existing
lazy loader. Neither command writes Git state or bypasses Terminal handoff.

### Windows live desktop regression

`tool/testing/mcp_global_desktop_e2e.py` exercises a disposable Runtime Host,
its real Agent PTY and two visible GPUI windows in separate projects. It
validates process-bound window IDs, Editor discovery/read/search, explicit
selection and wrong-owner rejection, ConPTY output search, full Git commit
message search, and Branch Compare patch read/search. The fixture checks that
Git HEAD and the worktree remain unchanged, and requires its own Host and
window processes to exit. On 2026-12-09 the fixed dual-GPUI candidate passed
all eight checks; the separate real Host-only preflight passed four checks.
The mixed Classic plus two GPUI windows subsequently passed all 12 checks
against two disposable repositories, including real unmounted Classic Editor,
recovered scratch, Markdown, PDF continuation to page 18, Git History beyond
the initial 32 commits, and Branch Compare continuation to file 23 of 27.
The Host exited normally (no forced termination), every owned process exited,
and both repositories retained their original HEAD and clean worktrees.
This proves the fixture's tested scenarios, not exhaustive live validation
of all providers, dirty-buffer races, or every possible Git projection.
The test requires explicit candidate executable paths and a fresh
`build/windows/mcp-global-e2e-*` directory. Optional `--classic` extends it
with unmounted Classic sources; this requires an independently built Debug
E2E App ID and the exact embedded support path. Use
`tool/testing/build_mcp_global_classic_e2e.cmd <fixture-directory-name>`
for that build. The fixture rejects a production Classic executable and
does not touch the installed application, real Host or user projects.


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
