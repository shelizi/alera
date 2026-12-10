# GPUI nested Source Control: center Diff and immutable original

Selecting one nested Git change opens the existing central read-only patch viewport instead of a limited sidebar excerpt. Staged shows HEAD-to-index; Changes shows index-to-worktree; Untracked uses the existing bounded one-page text preview. Conflicts are refused until a dedicated scoped resolution workflow is available.

The shared pager carries the exact nested scope, reviewed row, area, status ticket and filter revision for every request. Each worker reopens the selected worktree and uses the exact Git area and literal pathspec. Re-selection gets a new source ticket. Filter, multi-selection, refresh, mutation and repository changes invalidate the projection; stale results cannot restore an obsolete view. The shared virtual list retains old/new line gutters, hunk navigation, and the existing page/byte limits. Pages are live read-only observations, not a frozen cross-page snapshot.

Open Original on a staged or working-change row uses the existing immutable Git original tab: HEAD blob for Staged; index blob for Changes. Workspace-relative paths distinguish same-named files across nested repositories. No editable document or save path is created. New, untracked, binary, oversized and conflicting original blobs remain unsupported as before. Primary overlays do not destroy underlying tabs.

Regression tests compare staged and unstaged multi-page output and exact original contents against a real parent/child Git fixture, verify unchanged index/worktree bytes and refusal when child metadata disappears. Windows interactive acceptance is separate from headless and native type checking.
