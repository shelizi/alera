# Alera GPUI Source Control + Git Graph parity plan (2026-11-09)

## Scope and checkout

- Feature branch: `feat/gpui-git-sidebar-parity-20261109`.
- Reuse existing clean worktree: `.worktrees/fix-classic-realtime-watch-20261109` (the folder name is historical; the checked-out branch is the feature branch).
- Start point: `integrate/gpui-p0p1p2-20261108`. Do not modify the actively used integration worktree directly.
- Source of behavior: Classic's `workspace_git_diff_panel*.dart`, `workspace_git_history_ref_menus.dart`, `workspace_git_history_commit_menus.dart`, `workspace_git_history_surface*.dart`.
- UI must use GPUI Kit native popups/dropdowns/modals and preserve Classic interaction semantics. It need not duplicate Flutter pixel geometry.

## Parity matrix and priorities

| Feature | Classic behavior | Native baseline / progress | Target |
|---|---|---|---|
| Source Control status | Staged / Changes / Untracked / conflicts, correct file status | Area-aware snapshot and file filter; same path can occur twice | P0 completed in dedicated branch |
| Source Control selection | Ctrl/Cmd toggle, Shift range, batch stage / unstage / discard | Ctrl/Shift batch stage/unstage and confirmed tracked-only unstaged discard | P0 core complete; native UI acceptance pending |
| Source Control context menu | Stage, unstage, discard, open diff/original, copy path, open externally | Area-aware Git actions; immutable HEAD/Index tabs, external editor, content-verified Untracked Recycle Bin with two-click confirmation (no permanent-delete fallback) | Functional core complete; UI acceptance pending |
| Source Control layout | Flat/tree grouping, collapsible sections and folders, filtered counts, manual refresh | Native grouped/unified + flat/tree, section/folder collapse, accurate totals and refresh | P0 implemented; Windows UI acceptance pending |
| Source Control commits | Message validation, commit staged, amend / suggested message | Commit staged and two-step local Amend with exact HEAD/index snapshot, refuse upstream-reachable history rewrites, no force push | P1 Amend implemented; optional AI message suggestions remain |
| Git refresh | Timely repository / FS watcher updates, manual refresh reliable | notify 8.2 worktree + common Git-dir watcher; source-control updates on file changes, Git Graph ref history reload on external branch/Tag/HEAD changes, generation-safe single-flight refresh and manual fallback | P1 status and Graph invalidation implemented; sustained Windows UI/large-repo smoke pending |
| Git Graph ref list | Current ref first, favorites, local/remote/tag tabs; filters | All/Local/Remote/Tags tabs, case-insensitive scoped search, bounded 96-commit incremental Load More up to 512 without checkout | P1 bounded pagination implemented; full-repository server-side search remains |
| Git Graph branch right-click | Switch/worktree, compare, rename, pull, push, merge, rebase, archive, delete | History/Compare/Worktree/Switch/Merge prepare/Pull/Push, safe inactive rename plus current-branch rename only from owning live worktree | P1 owned rename + merged inactive local branch safe two-step deletion implemented; rebase/archival remain |
| Git Graph commit right-click | Preview, copy SHA/subject, branch/tag/worktree at commit, cherry-pick/revert/merge, resets etc. | Preview/copy, commit branch/tag/worktree creation; conflict-free Cherry-pick/Revert with explicit mainline 1/2 for two-parent merges and double-confirmation | P1 mainline implemented; octopus merge and destructive Reset actions pending |
| Existing worktree navigation | For branches checked out elsewhere, offer open corresponding workspace instead of duplicate checkout | Native branch context menu identifies matching worktree and revalidates branch before switching | P0; finish with tests |
| Branch compare | Current vs selected with explicit direction and original-file opening | Structured merge-base-to-target file list; direction toggle; per-file committed diff/original in read-only preview | P1 implemented, Windows UI acceptance pending |
| Git Graph topology | Commit lanes/parents, merges, graph scrolling; inspect commit diff | Native exact parent SHA + bounded Unicode lanes and connectors, fallback for invalid history | P1 completed code, Native visual acceptance still pending |
| History scope | All branches, favorites, selected ref, file/folder history | Implemented as bounded Native history options | P0 keep; P1 persistence of view state |

## Phase 1 — P0 source-control day-to-day parity

- [x] Split staged/unstaged/untracked/conflicts, retain both areas for files changed in both index and working tree.
- [x] Search/filter Git files, branch-aware refresh, correct per-area stage/unstage actions.
- [x] Ctrl/Cmd + Shift multi-select; batch Stage/Unstage with path and index validation.
- [x] Add area-group section headers, filtered/total counts, collapse/expand-all and flat/tree toggle, including collapsed folder rows in tree mode.
- [x] Add targeted two-click guarded discard for tracked unstaged changes from index, preserving staged state and all untracked files; unsupported/untracked deletion intentionally refused. Untracked removal requires a separate, explicit trash workflow.
- [x] Add GPUI Kit right-click menu for one/multiple Git files: Stage, Unstage, confirmed tracked-only Discard, copy relative path and preview diff.
- [x] Add Stage-specific diff preview (HEAD -> index) and Changes-specific diff preview (index -> worktree), plus original Git Blob (HEAD/Index) in Source Control read-only preview.
- [x] Add dedicated in-memory immutable Git original tabs showing exact HEAD/Index blob with close/focus, no Save/Save As/draft/Undo, separate from editable NativeEditor and no worktree writes.
- [x] Add Open Worktree File in Alera and Open Externally (optional ALERA_EXTERNAL_EDITOR executable, otherwise OS-associated app); canonical path confinement and symlink safety.
- [x] Add guarded Git Commit Amend: prepare exact HEAD/index/message preview, second-click confirmation; reject stale index, conflicts, pushed/reachable upstream HEAD, merge commit and no-op. Never force-push.
- [x] Add two-step Untracked OS Trash/Recycle Bin workflow: limit 80 regular files/32 MiB, SHA content fingerprint, index/status/path checks and exact replay protection, refuse symlinks and permanent-delete fallback.
- [x] Add explicit Copy to editable scratch from an immutable Git original tab: creates a new NativeEditor scratch with ordinary Undo and Save As; original Git Blob and worktree file remain unchanged.
- [x] Coalesce manual refresh requests when a previous snapshot is in-flight; discard obsolete first result and refresh again; reset pending queue across workspace switches. Dedicated in-flight UI smoke still pending.
- [x] Add scoped notify filesystem watcher for worktree and common Git metadata with bounded event channels, 250ms quiet window/1400ms maximum delay, linked-worktree Git ref detection, and coalesced Graph refresh on external branch/Tag/HEAD changes.
- [ ] Verify sustained large-repository Windows watch throughput and recover from platform watcher disconnects; add optional reconciliation fallback.

## Phase 2 — Git Graph first-class Native functionality

- [x] Current branch and favorite refs sorted ahead of ordinary branches.
- [x] GPUI Kit popup menu for graph branches: show history, compare local branch, open existing worktree, switch branch, prepare merge, copy name.
- [x] GPUI Kit popup menu for graph commits: preview, copy hash/subject, create local branch or lightweight tag at selected immutable Commit SHA with two-step confirmation.
- [x] Add explicit file-level current-vs-selected branch comparison (merge-base..target), direction toggle, per-file committed patch and original blob preview. Arbitrary two-ref selection is still a later UI task.
- [x] Render bounded actual commit parent lanes with parent IDs, Unicode lane connectors, branch labels and scrolling; explicit fallback when full topology cannot be represented. Windows native visual acceptance remains pending.
- [x] Add in-memory case-insensitive Commit/branch/tag search with author:/sha:/message:/branch:/tag: prefixes over the bounded snapshot; preserve original graph lane indices.
- [x] Add All/Local/Remote/Tags UI tabs filtering only visible refs, preserving favorites and selected Git commit; Remote tab loads remote refs as needed, without checking out a branch.
- [x] Add bounded incremental Git History loading from 96 by 96 Commit rows up to 512, retaining ref/file scopes and topology indices; verified on 110-commit temporary repository.
- [x] Add guarded delete of merged inactive local branch only: no live worktree owner, no protected main/master/develop, no unmerged commits; two-click confirmation, remote branches untouched.
- [x] Allow checked-out branch rename only from its owning worktree via `git branch -m` with HEAD/commit revalidation; other linked worktrees must be opened first, never force overwrite another ref.
- [x] Add explicit mainline 1 or 2 for two-parent merge Cherry-pick/Revert with in-memory conflict-free preview and exact apply confirmation; refuse root, octopus and ambiguous parent selection.
- [ ] Add full-repository indexed search beyond the 512-row memory cap and optional virtualized list for very large histories.
- [x] Add guarded "Pull branch without switching" (non-checked-out fast-forward with CAS) and "Push selected branch" (exact tracked upstream, no force) to Git Graph right-click. Reuse existing Git service and two-step confirmation.
- [x] Add explicitly confirmed selected-branch Pull/Push actions to right-side branch controls (no checkout, no force).
- [ ] Consolidate selected branch actions into the dropdown itself and share UX for Merge-into-current without checkout.
- [x] Guarded rename of inactive local branch: GPUI Kit input, two-step confirmation, refuse checked-out worktree and existing destination; preserve HEAD and other worktrees.
- [x] Create branch and lightweight tag at exact selected commit; validate refs, refuse collision, never move HEAD/index/worktree; show tags in selectable Git Graph list.
- [x] Implement single-parent Cherry-pick/Revert with conflict-free in-memory preview, exact HEAD/source revalidation and two-step confirmation. Dirty worktree, merge/root commit, conflict and stale preview must be refused.
- [x] Create a new managed Worktree from an exact Commit SHA with new local branch and two-step confirmation; preserve current HEAD, index and files; refuse ref/folder collisions.
- [ ] Add guarded delete and merge-commit mainline Cherry-pick/Revert. Active-branch rename needs a separate explicit worktree-aware operation.
- [ ] Put reset/rebase/drop/force/destructive operations behind their own later explicit preview + confirmation; do not implement them as unconfirmed right-click actions.

## Tests / gates

1. Every worktree operation validates the exact repository/branch at action time, rejects stale graph state and locked/prunable paths.
2. Do not switch the current branch merely to compare, merge, pull, push or open an existing worktree.
3. Do not mutate Git from render or hover. Writes use background jobs, bounded progress, action-busy guard and explicit confirmation.
4. TDD on temporary Git repositories: changed index + WT copy, rename/delete, working-tree dirtiness, invalid path, multi-select, diverged branches, graph merge.
5. Run `cargo test --lib` focused tests and `cargo check --bin alera-gpui-desktop` after each milestone; verify Windows actual UI with a separate smoke gate.
6. Phase commits stay in this feature branch. Integrate into active GPUI integration branch only after clean build, review, and checks; never force-update or clobber another session's changes.

## Known implementation gap at this checkpoint

Native graph now uses exact `GitCommitRow.parent_ids` with a native GPUI Canvas renderer: stable palette IDs for lane movement, per-parent curved connectors, filled/outlined commit nodes, HEAD highlighting, and compact branch/ref pills. Its layout budget is 512 commits / 12 concurrent lanes, matching bounded incremental history loading; sparse whole-repository search intentionally shows only commits without invented graph edges. Commit preview and right-click actions still use the existing validated Git services.

Third-party evaluation (2026-11-18): reviewed rgitui's GPUI Git graph approach, but avoid importing its full application / its separately versioned GPUI runtime into Alera's pinned `gpui-kit = 0.9.0`. The new renderer uses the mature Canvas and `PathBuilder` primitives already provided by GPUI Kit and keeps the tested topology model as a UI-independent module.

Remaining acceptance work: perform a Windows native visual smoke test against Classic for long-lived branches, nested merges, 3+ parent merges, search filtering and virtualized history scrolling; inspect performance with 512 rows, DPI scaling and light/dark theme; re-evaluate third-party layout integration only if exact topology parity cannot be attained safely.

## 2026-11-19 follow-up verification

- Commit `9508dff3c` aligns Canvas commit rows to Classic's 28px height / 16px lane pitch and adds an octopus three-parent merge regression.
- Rust standalone topology tests: **7 PASS / 0 FAIL**, covering linear and merge history, unrelated tips, invalid parent edges, 512-row budget, >12-lane refusal, and three-parent merges.
- Added reusable real-Git topology smoke source: `tool/testing/gpui_git_graph_real_repo_smoke.rs`; compile with `rustc --edition=2021 tool/testing/gpui_git_graph_real_repo_smoke.rs -o desktop_gpui/target/debug/graph_smoke.exe`.
- Actual Alera `main`, 512 commits using `git log main -512 --topo-order --format='%H %P'`: **PASS**, 4 lanes, 17 merge commits and 1,108 edges.
- Actual Alera all refs, 512 commits using `git log --all -512 --topo-order --format='%H %P'`: **PASS**, 5 lanes, 12 merge commits and 1,263 edges.
- Rust 1.98 Windows `cargo check --offline --locked --bin alera-gpui-desktop -j 2`: **PASS** with only existing `dead_code` warnings for `menu_item` and `PanelRight`.
- **Full Classic GUI parity is NOT DONE**: targeted Windows Git Graph checks now pass, but the remaining Classic interaction and appearance differences listed below still need validation.

## 2026-11-19 real Windows GUI smoke (isolated Native preview)

- Windows Rust 1.98 `cargo build --offline --locked --bin alera-gpui-desktop -j 2`: **PASS**, Native debug executable generated; only the two pre-existing unused-code warnings.
- Launched the built Native EXE through the interactive Windows desktop with isolated `ALERA_GPUI_STATE_DIR` and `ALERA_RUNTIME_DIR`; intentionally no CLI/Host connection and no PTY actions. The initially attempted non-interactive process did not surface a window, so only the subsequent **visible interactive** launch counts as GUI evidence.
- Source Control snapshot and Graph Toggle: **PASS**, 80 branch entries (bounded), 96 initially loaded commits, stable colored GPUI Canvas nodes and parent lanes, and visible branch/tag ref pills; the current repository's unrelated tracked modifications were not altered.
- Resized the right sidebar to inspect actual lane geometry. Commit right-click popup and `Preview commit changes` read-only patch: **PASS**. No destructive menu item was selected.
- `Tags` ref-tab shows tag entries; `sha:9508dff3` filters Commit rows to the correct result, and clearing the query restores unfiltered rows: **PASS**.
- Incremental `Load More`: 96 -> 192 -> 384 -> **512 Commit rows**, with the 512 cap displayed: **PASS**. Mouse-wheel scroll on the Graph commit list shows older rows and colored lanes: **PASS**.
- **Baseline gaps before the follow-up below:** Classic's full main-area Graph/history view versus Native's max-220px right-sidebar commit viewport; actual multi-DPI and light/dark theme inspection; nested and 3+-parent merges on the GUI (headless topology tests are not pixel parity); all Branch/Commit actions and favorite/compare flows; sustained 512-row performance and long-lived ref navigation.

## 2026-11-19 full-height Native Git Graph follow-up

- Added a transient, full-height primary content projection `native_git_graph_center_ui.rs`, opened from Source Control's `Open full-height Git Graph` action. The existing 220px sidebar Graph and its Git services remain available.
- Uses the same bounded `GitHistorySnapshot`, true-parent layout, Canvas lane painter, search input, Commit context-menu controller, and confirmation gates. No new Git writers or Host/PTY calls.
- The mixed-pane layout stays mounted but hidden while expanded; closing the center Graph, selecting an existing mixed tab, opening an Editor, or switching Workspace returns to the normal workbench. This is **not yet** a durable movable/splittable Git History Tab like Classic.
- Initial native smoke found that a `hidden()` style applied before `flex()` left Terminal consuming space underneath. Corrected the style order and verified the Graph now fills the center height on Windows.
- Suppressed misleading unrelated Host/favorites warnings in the center title when local Git history already loaded successfully.
- Rust 1.98 Windows GPUI `cargo check` and `cargo build`: **PASS**, two unchanged dead-code warnings. Standalone topology unit tests: **7/7 PASS**. Format and `git diff --check`: **PASS**.
- Interactive Windows GUI in a separate state directory without CLI or Runtime Host: fullscreen graph with merged colored parent rails and ref labels, `sha:9508dff3` filter and clearing, incrementally loaded **96 to 512** commits, mouse-wheel navigation through older commits, Commit context popup, and Close returning to the preexisting Terminal pane: **PASS**. No destructive menu action performed.
- **Remaining for full Classic parity at this baseline:** a persistent first-class movable/tabbed split-pane Git History identity, full Classic branch-perspective/merged-filter and comparison controls in the center header, unsaved Editor buffer acceptance, multi-DPI/theme parity, and performance/virtualization beyond the bounded 512-row scope.

## 2026-11-19 persistent mixed-pane Git History Tab (follow-up)

- Replaced the temporary center-only overlay with a proper `WorkbenchTabIdentity::GitHistory`/`WorkbenchTabKind::GitHistory` in the existing mixed-tab system, preserving the original Source Control sidebar Graph as an independent toggle. The Graph tab can be selected, pinned, closed, context-moved or dragged using the same mixed-tab paths as other views.
- Graph only owns a read-only presentation of the existing bounded history snapshot: no Host session creation/termination, no PTY claims, and no Editor buffer ownership or transfers. Primary/secondary panes choose which native Graph viewport to render by their active identity.
- Extended the existing **V1** workbench layout (Serde defaults and omitted fields for unchanged legacy JSON) with Git History tab open/pane/pin/active state and bounded all-branches/favorites/selected-ref view preferences. Graph-only secondary layouts stay focused on Secondary; closing the Tab drops all stale Graph flags. Missing older all-branches scope defaults to true only when restoring an already-open Graph Tab.
- Regression: `cargo +1.98.0 test --offline --locked --lib -j 2 git_history`: **10/10 PASS**, and broader `workbench_`: **58/58 PASS**, including pin/reconcile/close, no-clone cross-pane moves, V1 legacy/invalid-ref/favorites normalization, and prior read-only Git History tests. Native `cargo check` and Windows `cargo build`: **PASS** (two pre-existing dead-code warnings; unrelated shared Cargo incremental-lock notes do not affect exit status). Scoped `rustfmt --check` and `git diff --check`: **PASS**.
- Actual Windows Native UI launched from a **frozen Debug EXE** with isolated state and deliberately absent CLI/Runtime Host, backed by the feature worktree. Opened real Git Graph tab from Source Control; right-click **Pin tab**, then **Move to second pane**: **PASS**. Left pane retained its original placeholder; right pane rendered true colored merge rails. Relaunched: right-side active pinned tab restored with commit rows: **PASS**.
- Detected first-run scope regression (`All branches` reverting to `HEAD` after relaunch) and fixed it by saving Graph perspective with tab layout. The pre-fix V1 state reopened with `All branches` fallback; selecting `Current branch` wrote `git_history_tab_all_branches=false` and restored `HEAD` after relaunch; changing back to `All branches` wrote true and restored that perspective after a second relaunch: **PASS**.
- Closing the real Git Graph tab via its own X returned the original workbench UI; the isolated layout document omitted `git_history_tab_*` state after closing: **PASS**. No Git mutation, destructive popup, Host/PTy, or editor save action was exercised.
- **Not 100% Classic parity yet:** center header lacks Classic's merged-branch visibility/target selector and full branch comparison controls; actual mouse drag/drop across panes, dirty Editor buffer preservation with real Host + split panes, light/dark/multi-DPI, and sustained 512-row performance remain separate GUI acceptance items. Small window/vertical split needs responsive metadata truncation.

## 2026-11-19 branch perspectives / read-only comparison follow-up

- Main Graph Tab gains a Classic-style **Perspective** dropdown with current branch, all branches, favorites, and exact local/remote branch views, plus a **Compare branches** dropdown that reuses `compare_branch_files` (HEAD vs selected branch, forward/reverse for an explicitly selected local branch) without any Git writers or UI-initiated checkout. Both menu callbacks reject stale Workspace generations and refs absent from the bounded current snapshot. Source Control's Show Branch History now clears all-branches/favorites when selecting an exact ref.
- **Correctness fix:** `GitHistorySnapshot::load_filtered` formerly enumerated every local branch tip even with `all_branches=false`. The Current perspective now walks only HEAD, while retaining visible branch-tip labels. Exact `refs/remotes/*` selection no longer requires the all-branches switch; ambiguous shorthand still fails. Added git2 test for a genuinely divergent local branch, in addition to exact remote ref regression.
- Favorites/ref/all-branches preferences reuse the existing workspace-local **V1** layout serializer. Long (up to the bounded current inventory of 80) branch lists are **scrollable** with a viewport-relative 160–480px popup max; the center header now truncates oversized title/status text and in split mode shows one ref badge and omits the secondary author column to prioritize Commit subjects.
- Tests before GUI fixes: Rust 1.98 `cargo check` and Windows Native `cargo build`: **PASS**, two pre-existing dead-code warnings. Targeted `cargo +1.98.0 test --offline --locked --lib -j 2 git_history`: **11/11 PASS**, including the divergent-branch scope test and exact remote ref selection. New menu scroll + compact pane changes re-checked and rebuilt with Rust 1.98: **PASS**.
- Real Windows Native GUI in a **frozen Debug EXE** with isolated state and absent CLI/Runtime Host: perspective dropdown opened; exact local ref changed the graph scope; max-size menu initially overflowed and after viewport-scroll fix was scrollable within the window: **PASS**. Read-only comparison of `feat/gpui-git-history-tab-20261119` vs HEAD gave **0 changed files**; comparison of a much older branch safely refused beyond the 128-file limit instead of mutating state: **PASS**.
- Actual mouse **drag/drop** of Graph Tab from Secondary onto an existing Editor tab in Primary moved it to the main tab strip and collapsed the empty split: **PASS**. A separate unsaved scratch Editor containing `GPUI_HISTORY_TAB_PERSISTENCE_TEST` retained content after dragging, switching tabs, and app restart with workspace-specific recovery: **PASS**. Dropping onto an empty tab strip did not move the Graph, so a destination tab or the tab context menu is currently needed for this drag path. No real Host/PTY running in the isolated smoke, so Host-attached dirty-buffer behavior is not yet claimed.
- **Remaining Classic parity:** three-mode merged-branch visibility (show all, hide merged names, hide merged lanes), broader comparison result presentation in center pane, searchable branch chooser beyond the current 80-ref snapshot cap, extreme narrow split, light/dark DPI checks, sustained 512-row performance, and live Host/PTY + unsaved Editor acceptance.

## 2026-11-19 Classic merged-branch visibility and target parity

- The Native Git Graph now offers the three Classic **Merged Branch Visibility** display modes: Show All, Hide Merged Names, and Hide Merged Graph, with a separate **Merged Into** exact local/remote target selector (default: current HEAD). Controls appear in the all-branches History Tab view only; the Source Control graph uses the same projected history for consistency. All old branch/commit selection and Git compare/preview actions still use real Git OIDs.
- Merge ancestry is computed during the existing cancellable **background** Git snapshot load, using exact enumerated refs and `Repository::graph_descendant_of` (plus equal-tip ancestry). Missing or unsupported targets safely disable filtering; no arbitrary revspecs, checkout, merge, or write operations are introduced.
- `GitHistorySnapshot::display_commits` clones bounded rows before removing merged branch ref badges or collapsing the reachable target commits into one presentation lane. The snapshot's real `parent_ids` and `parents` remain intact for Git operations; merge icons use the projected parent count, while context-menu safety gates retain the real parent count. Missing target commits beyond the loaded page fall back to name-only filtering, with a center hint.
- The two preferences round-trip through optional, normalized **V1** workspace-local layout fields, without changing schema version; closed Graph tabs drop their inert filter keys. The merged-target popup is viewport-height-scrolled like the perspective menu.
- Unit tests: real Git ancestor semantics (merged vs divergent, remote branch and invalid revspec), Classic multi-merge one-lane projection, retained real topology, and V1 backward compatibility: **3/3 targeted merged tests, 13/13 history, 58/58 workbench PASS**. Rust 1.98 `cargo check` and Windows Debug `cargo build`: **PASS**, only the two unchanged preexisting unused-code warnings.
- Windows isolated UI smoke in a frozen Debug EXE (no CLI/Runtime Host): **Show All** rendered true merge rails and branch tags; **Hide Merged Names** removed merged tip labels but preserved rails; **Hide Merged Graph** displayed a single continuous lane without removing rows. Selecting the exact `feat/gpui-history-branch-perspective-20261119` target changed the projected upper graph. On relaunch both Hide Merged Graph and the specific target were restored: **PASS**.
- **Still open for full Classic parity:** searchable branch selector beyond the bounded 80-ref inventory, fully surfaced bidirectional comparison in the center view, extreme narrow-pane/multi-DPI themes, sustained 512-row stress, and real Host/PTY mixed-pane acceptance. This isolated smoke did not execute Git mutation actions.

## 2026-11-19 searchable branch picker and >80-ref inventory follow-up

- The old `MAX_BRANCHES=80` was **not merely a menu limit**: Git History's snapshot silently omitted later branches. The Native read-only branch inventory now has an explicit **2,048-ref cap**, independent of the 96–512 commit graph page and the existing **80-alias file rename history guard**. Git Graph exposes a live case-insensitive local/remote ref picker, capped at **32 rendered search results**, while quick popup menus show 24 actions and Source Control sidebar shows up to 96 branch rows to avoid frame hitches. All overflow counts and the hard inventory cap are disclosed in UI.
- Branch inventory now enumerates **local and remote** refs regardless of HEAD, single branch, favorites or all-branches history perspective. Actual Git revwalk remains scoped to the selected perspective. Remote candidates are selectable only by an exact `refs/remotes/*` identity, never ambiguous shorthand/revspec syntax.
- Picker actions serve all three surfaces: **Perspective**, **Merged Into** and local-only **Compare with HEAD**. The Windows IME-aware QuickOpenInput is focused immediately on open. Results are matched to the currently loaded snapshot and guarded by the Workspace generation before any action. Search input is transient, and switching Workspace clears it; only the preexisting safe perspective/target preferences persist in workspace-local V1 state.
- Regression: fixture with **125 local branches + remote ref** found the last branch beyond legacy 80, confirmed local/remote filtering and 32-result rendering bound; HEAD was unchanged. Additional HEAD-only inventory assertion verifies that a remote can be found after a perspective switch. `cargo +1.98.0 test --offline --locked --lib -j 2 git_history`: **14/14 PASS** after the fix. Workbench regression: **58/58 PASS**. Windows Rust 1.98 Native build: **PASS**, two preexisting unused-code warnings.
- Real Windows Native GUI with frozen EXE, isolated state and no CLI/Host: picker showed **342 loaded refs**; searched and opened `perf/terminal-ui-output-budget` (not visible in first 80). Initially the single-branch view omitted remote refs; this was repaired. Retested from **Current branch**: `origin/rust-codex-claude-providers` was found as **1 remote match/342 refs** and opened its own read-only history: **PASS**. From All branches, the same remote was selectable via the **Merged Into** picker; if its tip lay outside the loaded page, the UI explicitly displayed **Target beyond loaded page** instead of fabricating lanes. Searching `feat/gpui-merged-branch-visibility-20261119` via **Compare** opened Source Control with a safe **0 changed files** result: **PASS**.
- Current limitations: this bounded in-memory picker does **not** claim exhaustive results for repositories with **over 2,048 refs**; a separate unmerged prototype branch `feat/gpui-search-all-refs-20261119` contains an alternative background exact-ref search and must be reviewed/deduplicated separately, not blindly co-merged. Remaining Classic parity includes center-pane bidirectional comparison result presentation, 512-row stress, narrow/high-DPI theme QA and live Host/PTY acceptance.

## 2026-12-24 alignment with Classic (supersedes the safety limits above)

The Explorer, the Git changes list and the Git Graph now follow Classic's layout, menus, wording and confirmations. Where earlier sections describe stricter native rules, this section is the current behavior.

- **Explorer:** Classic's menu order, rename and create dialogs, multi-selection, drag and drop, and one trash confirmation. "Move to Folder" and "Copy into Folder" are gone because Classic has neither.
- **Changes list:** Classic's groups, status letters, line counts, selection bar, commit form and commit actions. Staging and unstaging no longer require saved editors, because they change only the index.
- **Commits panel:** the sidebar list has its own history, independent of the graph tab, with a resizable divider, single-line rows and expandable file lists.
- **Git Graph tab:** one 44px toolbar and 28px rows without a column header. A plain click opens the commit in its own tab, and the first opening centers the checked-out commit. The current branch is green and its upstream blue. Search and the Ctrl/Cmd two-commit comparison stay as native extras.
- **Reversed safety decisions:** the two-step reviews became one Classic confirmation. Pull may create a merge commit. Reset (including Hard), Drop, Rebase and Discard All are available without the earlier refusals for published commits or protected branches. An unmerged local branch can be deleted after a second question.
- **What still protects work:** Reset, Drop, Rebase and forced branch deletion first write a ref under `refs/alera/`. Discarded untracked files go to the operating system trash. A ref that moved since the menu opened refuses the operation. Conflicting merges, rebases, cherry-picks and reverts are aborted. Amend still refuses merge commits and commits already on the upstream.
- **Repositories:** the panel lists every repository in the workspace with a rescan action, and the selected one gets the full panel. This replaces the reduced panel for nested repositories. A workspace in a subfolder of a repository shows and changes only its own files.
- **Renames and submodules:** a renamed file is one row marked `R`, and staging, unstaging and discarding cover both paths. A submodule row expands to the files of its new commits and of its working tree, which are read-only there. Edits that exist only inside a submodule cannot be staged from the parent, and a submodule with uncommitted work cannot be discarded.
- **Limits:** All Changes shows up to 500 files and 1 MiB, and a commit message may be up to 64 KiB.
- **Smaller items:** the branch or tag selected in the graph is amber unless it is the current branch or its upstream, the commit form offers the same dictation controls as the Terminal Composer, and the Explorer lists symbolic links as leaf rows and omits the chevron of an empty folder. A link opens its target only when that is a file in the workspace.
- **Diff tabs:** a click on a changed file opens its diff in a preview tab with an italic title, and the next click in the same pane replaces it. A double click, **Keep Open** or pinning keeps the tab. The open-beside modifier uses the other pane. A file clicked in the Commits panel opens its own tab, named after the file and the short hash, in the same preview slot; Open All Changes opens the whole commit. Commit tabs do not start pinned. Up to 32 commit tabs stay open, and then the oldest unpinned one in the background closes. Quick Open's open beside uses the preview slot of the other pane too, until the file is edited or kept. Files clicked in the Explorer open to stay, as in Classic. Diff tabs can be split, moved, pinned and closed like other tabs, follow later Git changes, and come back after a restart. The tab strip scrolls to a newly selected tab. The code is in `src/git_working_diff_tabs.rs`, `src/native_working_diff_ui.rs` and `src/native_commit_tabs_ui.rs`.
- **Ignored-only folders and links:** while ignored files are hidden, a folder that holds nothing else is hidden too, unless it contains an empty folder. An untracked symbolic link can be discarded: the link itself moves to the trash and its target is never touched. Status messages count a renamed file once.
- **MCP:** the native tab list includes worktree diffs, as file comparisons with instance numbers above 2^40, so a running older host accepts them. Reading one returns the page that is loaded in the app. When the list is full, the oldest diff and commit tabs are left out.
- **Submodules inside submodules:** one plain row whose click opens its recorded commit change, the same as Classic. Neither version expands them.
- The `workbench-graph-smoke` scenarios compile, but their expectations of the old sidebar layout were not rewritten or run.
