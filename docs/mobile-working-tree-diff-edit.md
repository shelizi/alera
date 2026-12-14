# Mobile working-tree Diff editing

The shared working-tree patch pane offers Edit working file for a complete
unstaged, untracked or legacy combined diff on a writable Host. A staged or
committed comparison remains read-only. The selected change or search hit
provides a new-side source line and literal evidence. A deletion-only block
has no new-side line; the editor opens without inventing a position.

Before opening the editor, download the complete saved UTF-8 file within the
existing 256 KiB edit limit and re-read the exact Git path/area/context.
Require the original patch, a complete new snapshot and exact source-line
evidence. Reject a stale patch or missing source; cached data never authorizes
an edit. The working-tree Diff and Source Control panel inherit the retained
workspace-tab draft/saving guard.

The existing text editor receives the verified SHA-256 baseline and the exact
authenticated connection. It provides a collapsible, read-only original diff
reference above the live editor, or a bottom sheet on short screens. The
original reference is not regenerated as the draft changes. All existing
editor commands, explicit save, undo and autosave are reused. The Host checks
the baseline hash; manual and automatic saves refuse a replaced connection or
an existing protected draft. A rejected write retains the local draft.

After an acknowledged save, invalidate mutable Git status/working-tree patch
reads and file browse caches, preserve viewport and committed history caches,
refresh the diff and refresh the desktop changed-file catalog if applicable.
No operation stages, unstages, creates a deleted file or applies a patch
directly to the disk.

## Selected change restoration

The unstaged tracked-file view offers Restore change block and Restore one
line. Both prepare an ordinary unsaved editor draft, using the exact selected
block from the fresh patch and a complete index-to-worktree patch. The full
new side must reconstruct the saved UTF-8 file byte for byte, and the
original block coordinates and contents must match. Raw CRLF/LF and EOF
markers are preserved. Pure insertions/deletions and equal-size replacement
blocks offer explicit line choices; unequal mixed blocks require whole-block
restoration. Untracked, staged, committed, truncated, binary, lossy, special
mode or unsupported/quoted-path patches are not restoration sources.

Restoration never writes automatically, even when editor autosave is enabled.
The user reviews and manually saves the draft or discards it. Before saving,
refresh the full comparison and require the same snapshot, then use the
existing Host SHA-256 conditional file save. This is a fresh comparison
followed by a file CAS, not a transaction locking the Git index. No index
write is performed. Other edits outside the selected block are preserved.
Real Git fixture tests cover partial/full patch matching and verify that
planning changes neither disk nor index.

## Selected block and line Stage / Unstage

The Host advertises mobileWorkspaceGitPartialStageV1. The unstaged tracked
file patch offers Stage change block / Stage one line, and the staged patch
offers the corresponding Unstage operations. The client sends only the
selected exact patch digest, area, context mode, changed source coordinate,
display evidence and optional line index. It cannot submit an arbitrary
patch, command or replacement blob.

The Host reconstructs the exact current libgit2 patch, verifies the selected
block against complete literal UTF-8 source contents, and prepares an
owner-, workspace-instance-, HEAD-, full-index- and content-bound review
token. Only ordinary existing index entries with unchanged regular mode,
no conflicts, literal source contents within 256 KiB, and a complete bounded
patch are eligible. Repository filters, special modes and lossy normalized
sources are not inferred. Unequal mixed replacements and oversized line
selection lists require whole-block selection.

After explicit confirmation the Host takes Git's per-worktree index.lock,
recomputes the exact review, creates the content-addressed blob and builds
the private replacement index. It verifies all serialized semantic index
entries and flags, rechecks the original index bytes, HEAD and stage source,
then publishes the synchronized replacement through the lock file. Existing
locks are never removed; the working tree is never written. This protects
against ordinary concurrent Git index writers, not arbitrary programs that
ignore Git locks; HEAD and worktree are rechecked but not separately locked.
The receipt must match the exact selection and review token. The phone
never retries an uncertain mutation; it invalidates mutable Git reads and
refreshes before another explicit action.

Hosted pull-request list, details and diff parity remain follow-up work.
