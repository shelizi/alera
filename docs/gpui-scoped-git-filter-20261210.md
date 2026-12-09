# GPUI nested Source Control: live file filter

The independent nested Source Control panel now has an immediate filename/path filter, visible/total row count, clear-filter action and distinct no-matches state. It uses the existing Classic-style case-insensitive substring matching and Native input widget.

Changing the query clears selection and range anchor, removes the old patch, and increments a search revision independent of the repository/operation ticket. Old row clicks, explicit editor callbacks, selected/group actions and late diff results are refused rather than acting on a hidden or unrelated file. An already-running worker still completes and clears its busy state. Repository switches reset the filter; refreshing or mutating the same repository retains the query.

Stage/Unstage Matching operate only on the displayed reviewed group. Group-wide actions remain disabled on truncated snapshots. Commit, branch changes, Pull and Sync continue to evaluate the full repository status, including conflicts and changes hidden by the filter. The scoped writer still verifies the reviewed rows against fresh Git status before any mutation. Windows pointer and IME operation remain separate acceptance items.
