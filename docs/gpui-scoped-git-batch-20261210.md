# GPUI nested Source Control: batch stage and unstage

Classic supports selecting and operating on multiple changes in Source Control. The separate Native nested-repository panel previously offered only one-file Stage and Unstage. This change adds ordinary click selection with diff preview, Ctrl/Command toggle and Shift range within an area, selected Stage/Unstage counts, a clear-selection action, and per-area Stage All/Unstage All. It reuses the existing 120-file index writer limit and keeps the existing individual actions.

The selection belongs to the current nested repository snapshot. Refresh, repository selection, and mutation clear it. Selected batches validate every reviewed row against a fresh exact scoped snapshot, rejecting changed/missing rows and duplicate paths before writing the index. Group-wide actions are disabled for a truncated snapshot. Staging and unstaging never write worktree files, select additional unseen changes, or fall back to the outer repository.

Regression coverage includes selection ranges and toggles, mixed area filtering, duplicate and stale rows, and a real parent/child repository fixture with modified, deleted, untracked and excluded files. The fixture compares the parent index bytes and verifies both worktree contents and child status before and after the batch. Windows native pointer interaction requires separate acceptance.
