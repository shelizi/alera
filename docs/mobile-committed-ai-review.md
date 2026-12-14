# Mobile committed AI review

Mobile committed comparison and historical file patch screens expose an
AI menu for Reading Diff and Code Review. Both prepare the original
**committed** two-tree comparison before enabling Run review. Preparation
does not launch an AI process, send source code to a provider, apply a patch,
or read working-tree drafts. A preparation-only Host advertises
`mobileCommittedAiReviewPreparationV1`; the full menu requires
`mobileCommittedAiReviewV1` as well.

`mobile.workspaceGit.aiReviewPrepare` accepts only:

| Field | Meaning |
| --- | --- |
| workspaceId | Registered active workspace |
| baseCommit | Complete lowercase 40-character SHA, or null for empty tree |
| targetCommit | Complete lowercase 40-character SHA |
| relativePath | Optional exact repository-relative changed file; null for comparison |
| includeBranches | Existing explicit branch-history scope (default false) |
| selectedTag | Optional existing visible tag identity; omit when not selected |
| kind | readingDiff or codeReview |

The Host checks reachability from HEAD or the existing opted-in branch/tag
scope, both commit identities, the canonical registered root, and nested
registered workspace boundaries. The patch comes from immutable Git trees,
never from a truncated display preview or caller-supplied source. A complete
comparison is bounded to 200 files, 4 MiB, 100,000 source rows and 64 chunks.
The Code Review anchor index has a shared 16 MiB allocation budget so
repeated long paths cannot amplify the patch into unbounded memory. Oversized,
unreachable or disallowed comparisons fail instead of silently reviewing
partial input.

The preparation receipt binds workspace and instance ID, exact base/target,
file and ref scope, review kind, SHA-256 of the complete diff, byte/file/chunk
counts, and the effective diff-only AI Assist agent/model/reasoning/timeout.
The review token includes the canonical root, nested workspace scope, settings
identity, instruction digest and rubric. It is a comparison fingerprint, not
an authentication token.

Generation uses `mobile.workspaceGit.aiReviewGenerate` with an exact
`selection` object, `reviewToken`, fresh UUIDv4 `requestToken` and
`confirmed: true`. The Host recomputes preparation before launching and
rechecks workspace/instance, root, nested scopes, reachable commits/tag,
AI model and instruction digest before each chunk and before delivery.
Progress and cancel use `mobile.workspaceGit.aiReviewProgress` and
`mobile.workspaceGit.aiReviewCancel` with just the request token. The
authenticated connection owns its run; another connection cannot query
or cancel it. At most two runs may be admitted per Host process, one per
connection. Disconnect, explicit cancel or deadline retires the run.

The UI displays the exact model, diff byte count, file count and chunk
count before confirmation. Leaving the route, backgrounding the app,
changing connection or canceling discards late results. A completed result
echoes the entire preparation and request token; the client refuses a
different receipt. No result is applied to a Git tree or working file.

The shared Rust `reading_diff::committed_review` module reuses the Reading
Diff compiler and chunk merger, with the Classic CodeReviewV1 response
schema. Model findings may refer only to numbered added/deleted rows; paths,
side, source line, and evidence are derived locally from the immutable
patch. Unknown fields, invalid coordinates, duplicates and incomplete
chunk results fail closed. Binary-only Code Review has no textual findings
and is rejected. A Reading Diff is a non-applicable display, not a patch
to apply.

The runner reuses the existing Host AI Assist command planner and the
Classic diff-only policies for Codex, Claude, Pi, Copilot and Grok. It
executes in a disposable directory, uses structured output where available,
disables tools/MCP/configuration as supported by each installed CLI and
never passes a phone-supplied command or prompt. Codex uses a restricted
filesystem configuration and an allowlisted subscription environment;
Grok's temporary home copies only its existing auth file. Windows Copilot
must resolve to a native executable because its CLI prompt is an argument,
not private stdin; no batch-shell fallback is used for that untrusted text.
Other installed launchers must accept the exact restricted flags or fail;
there is no less-restricted retry. On Windows the runner owns a kill-on-close
Job Object, and on Unix it owns a process group. It bounds stdout to 1 MiB,
stderr to 512 KiB, model replies/results to 512 KiB and the overall
generation to 900 seconds. Reading Diff can repair a compiler-rejected
plan once per chunk. Code Review never silently discards invalid findings.

These CLI restrictions are not a general sandbox for a compromised local
agent executable. The selected provider may receive the full committed
diff and charge for generation. Cancellation cannot retract data already
sent to that provider. No source or findings are persisted by this feature.
Code Review shows severity, exact source path/side/line, evidence and
suggestions; Reading Diff uses a lazy, non-applicable display without
invented source coordinates.

Classic Code Review now imports the shared grounded Rust validation path
through a native-owned immutable review session. Classic retains its existing
diff-only agent runner, confirmation dialog, progress/cancellation and
in-memory result cache; it no longer maintains a separate Dart diff-anchor
parser or model-response validator. The existing Classic Reading Diff
continues to use the shared Rust compiler with its established UI and cache.
The Classic Code Review native integration and a live Claude review of a
synthetic arithmetic regression have passed. This is not a live mobile Host
or physical phone acceptance test. No arbitrary command or patch apply
route is admitted.

## Working-tree Reading Diff

Hosts advertising `mobileWorkingTreeReadingDiffV1` also accept a selection
with `workingTreeArea` set to `staged`, `unstaged`, `untracked` or
`all`. Both commit fields must be null/absent, branch scope must be false,
and no tag is accepted. The operation is Reading Diff only. The source
control screen supports all files or one area; the file diff and shared
desktop working-tree tabs also support exact file/area selection.

Staged means HEAD-to-index (including an unborn HEAD). Unstaged uses the
index blob and the exact saved UTF-8 bytes from a bounded pinned no-follow
workspace reader. Untracked means non-ignored, non-indexed regular text
files; Git's workdir delta list provides file identities only. No Git
filter, hook or shell is invoked to obtain the submitted text. The
unstaged text snapshot is literal disk text, so configured clean-filter
or EOL normalization may differ from Classic's displayed Git patch.
Unsaved editor buffers are not included. Each area is compiled separately
even for the same filename; combined scope does not collapse staged and
unstaged edits into HEAD-to-worktree.

Working-tree receipt `areas` contains the ordered area, file count, raw
bytes and chunk count. The combined fingerprint includes each area's
SHA-256 and file count. The same 4 MiB / 200 file-area entries / 100,000
rows / 64 chunks apply in total. Live text or index blobs paired with live
text are limited to 512 KiB each. Unsupported binary/non-UTF-8 live files,
links, submodules, index conflicts and mode-only live changes fail closed;
select supported regular text files rather than silently omit changes.
Staged binary metadata can be represented without binary contents.

Generation recomputes the complete selected snapshot before invoking an
agent and verifies the current snapshot digest again before returning
results. The original approved bytes remain immutable during execution.
If the disk or index changed, the result is rejected and the user must
prepare and confirm again. The UI shows separate area summaries and
non-applicable diffs, with explicit confirmation that these unpublished
changes will be transmitted to the configured agent. This feature does
not stage, write, commit or apply anything.
