# Ghostty VT migration (experimental, phase 18)

The target is to replace the native GPUI terminal's Alacritty engine without
changing Alera's Runtime Host, PTY ownership, session IDs, reconnect protocol,
or Flutter clients during the initial migration.

## Current implementation

- `ghostty_vt.rs` binds the official libghostty-vt 1.0.2 C ABI, checks the
  loaded release, owns the terminal handle, and exposes raw-byte ingestion,
  reset, resize, and plain screen text for diagnostics.
- `ghostty_vt_render.rs` owns persistent RenderState and row/cell iterators,
  copies physical cells (including wide-cell spacers), resolved explicit RGB
  colors, native decoration flags, dirty state and cursor position into Rust.
- `ghostty_projection.rs` projects the native render frame into the GPUI
  `StyledRow`/physical-cell contract, configures the Classic theme palette,
  and materializes cursor presentation and supported decorations.
- `terminal_grid_smoke --ghostty` uses that projection with the same
  production GPUI row renderer and replay fixture as Alacritty.
  This is fixture-only, not a live Host backend.
- `ghostty_vt_history.rs` configures native scrollback (10,000 lines and
  32 MiB by default, page-granular limits), exposes native viewport
  scrolling and input mode queries, and provides bounded feed/tick search.
  Native search is an experiment only: measured on the pinned DLL, it
  folds ASCII case but not Unicode case (Äbc vs äbc), and matches ANSI
  concealed text. Do not use raw native search results in the Alera UI.
- `ghostty_vt_grid.rs` reads retained physical rows without scrolling,
  masks concealed cells, and copies Unicode graphemes while native refs
  are valid. `ghostty_search_compat.rs` uses the existing Alera literal
  matcher, capped results and revision fencing, with a per-turn cell
  budget. Scrolling does not invalidate content coordinates; output,
  resize, reset and history-limit changes do.
- `ghostty_vt_selection.rs` installs native tracked range, rectangle, word
  and line selections. Native row selection ranges are projected into the
  Classic selection color. Copy reads the visible grid with concealment
  masking, wide-grapheme handling, and soft-wrap joining; it is bounded
  to 262,144 physical cells and 1 MiB. It never writes the OS clipboard.
- `ghostty_vt_input.rs` binds native keyboard, mouse, focus and paste
  encoders. The keyboard and mouse modes are synchronized from the
  terminal. Composition events produce no raw key bytes; actual IME
  commits still belong to Alera's existing commit gate. Mouse encoding
  uses physical cell geometry and a persistent same-cell motion tracker.
  Text paste checks for unsafe input, requires explicit confirmation
  when appropriate, sanitizes control bytes and caps output at the
  existing 4096-byte Host budget. No write_pty or clipboard callback
  is installed; all results are owned bytes for the caller.
- `ghostty_vt_snapshot.rs` captures private native snapshots with a 32 MiB
  per-snapshot bound, 1 MiB unfinished VT/UTF-8 continuation limit and
  incremental restore (at most 16 records per advance). FINISH, complete
  source length, version and geometry must validate before publication.
  History is restored compressed where supported. Kitty images are
  deliberately not restored yet. No serialized snapshot is accepted
  from an external source, and none is automatically saved or uploaded.
- `ghostty_stream_mirror.rs` connects to the existing authenticated
  TerminalDock staged snapshot and raw delta paths when enabled. Mirrors
  are created from a fresh Host snapshot; they retain the native parser
  during validated reconnects, respect ConPTY resize reports and
  accepted viewport changes, and are discarded on CLI fallback or native
  failure. Native checkpoint restore is explicitly generation, cursor,
  geometry and source revision fenced. No native handle crosses threads.
- Handles remain thread-confined. No borrowed native data survives a frame.
- The shared VtScreen facade now supports the experimental visible
  backend. Compile with `ghostty-vt-experiment` and set
  `ALERA_GPUI_GHOSTTY_VISIBLE=1` to select it at the next authoritative
  Host snapshot. `ALERA_GPUI_GHOSTTY_MIRROR=1` remains mirror-only.
  Rendering, cursor, history scroll, visible-only Unicode search, word
  selection and fenced code copies use the same active grid. Native
  failures retire the mirror and invalidate stale search/selection
  coordinates; Alacritty retains its independently updated grid.
- Main and detached terminal keydown routing uses native Ghostty encoding
  for named keys and control letters, and directly typed ASCII in Kitty
  mode when a physical key can be identified. Repeat events use the native
  encoder; release events require a recorded accepted press, exact Host
  identity and parser generation. Deduplication uses the original ASCII
  character rather than the Kitty escape sequence. Native Unicode/IME
  commits retain the existing TextInput path. Main/mixed and detached
  focus/blur handlers emit DEC focus reports only on an authorized live
  target. Focus-out after the active target changes is conservatively
  dropped rather than sent into another tab. Full OS activation/IME
  behavior is still subject to real Windows acceptance. Clipboard paste and path drops use
  the selected backend; unsafe paste refuses rather than silently falling
  back. Composer submission remains an explicit separate flow.
- Main, mixed split and detached grid rows now route measured pointer
  positions through the visible backend. In Ghostty mode, left drag
  selects physical cells and Alt drag selects a rectangle. Shift bypasses
  application mouse tracking. The selection anchor is an absolute retained
  grid coordinate, fenced to the exact Host cursor and screen revision.
  Copy temporarily installs the native selection and reads visible-only
  text; the native selection is then cleared to prevent stale highlights.
  Wide-cell paint ranges include both halves. Left/right/middle
  press/drag/release, hover and wheel events use Ghostty native mouse
  encoding when requested; capture matches the button, Host identity
  and parser generation. One capture at a time is supported; simultaneous
  button chords are not represented by the GPUI pressed-button event.
  Local
  wheel scrolling uses native scrollback and preserves an active range
  anchor. Main-window reports require the exact active observed Host tab.
  The UTF-8 Host queue still cannot carry arbitrary legacy binary mouse
  reports; these are refused rather than corrupted. Native drag-edge
  autoscroll is now armed by actual mouse motion on the first/last cell
  row, moves two lines every 80 ms, and keeps the absolute selection
  anchor. Every tick is fenced to the same tab, output cursor, geometry
  and content revision; release, blur, interior motion or a stale grid
  ends the gesture. The legacy inner split preview interaction remains
  pending.
- Both experiments are disabled by default. No write_pty or clipboard
  callbacks are registered. Dual parsing and history consume additional
  memory and CPU. The 8x16 pixel cell size is a text-only placeholder;
  live pointer encoding now uses measured row bounds and DPI. Kitty image
  drawing and all physical key variants (including IME-specific and
  platform accelerators) are not yet integrated.

## Reproduce Windows x64 SDK tests

Download the official 1.0.2 Windows x64 archive from:

https://release.files.ghostty.org/libghostty-vt/1.0.2/ghostty-vt-1.0.2-x86_64-windows-gnu.zip

Expected SHA-256 from the official release SHA256SUMS:

`f16ec4c167631e7feb24b9793d1f4b8e9b922e959c900dee984b111bb94a8fa8`

Verify the signed release manifest as described at
https://lib.ghostty.org/vt/installing.html before distributing artifacts.
The initial test checked the HTTPS manifest hash. Phase 12 subsequently
verified the official ZIP's Ed25519 minisign signature AND signed trusted
comment using the published Ghostty public key and Python cryptography.
The verified ZIP digest and exact runtime-member digests are pinned in
`tool/release/ghostty_vt_windows_sdk.ps1`.

Extract outside source-controlled files, e.g. under desktop_gpui/target.
From desktop_gpui in PowerShell:

```powershell
$sdk = (Resolve-Path 'target/ghostty-sdk/ghostty-vt-1.0.2-x86_64-windows-gnu').Path
$env:GHOSTTY_VT_LIB_DIR = Join-Path $sdk 'lib'
$env:PATH = "$(Join-Path $sdk 'bin');$env:PATH"
rustc --edition=2021 --test src/ghostty_vt.rs -L "native=$env:GHOSTTY_VT_LIB_DIR" -o target/ghostty_vt_test.exe
if ($LASTEXITCODE -ne 0) { throw 'Rust compilation failed' }
& target/ghostty_vt_test.exe
if ($LASTEXITCODE -ne 0) { throw 'Ghostty tests failed' }
```

The import library links the official DLL; the SDK must be installed explicitly.
The Cargo feature can also be selected using
`cargo test --no-default-features --features ghostty-vt-experiment --lib ghostty_vt`
with the same environment. Normal builds do not link or require Ghostty.

Run the projection and cross-engine tests:
```powershell
cargo test --locked --no-default-features --features ghostty-vt-experiment --lib ghostty_
```

Run the native GPUI grid/pixel fixture on a Windows desktop (requires
DirectX and the GPUI build dependencies):
```powershell
cargo run --locked --example terminal_grid_smoke --features terminal-visual-smoke,ghostty-vt-experiment -- --ghostty --devin-replay
```
Repeat without `--ghostty` to exercise the original engine. Remove
`--devin-replay` to use the synthetic mixed-width box fixture.

### Windows native GPU acceptance (2026-12-07)

The first native build was interrupted by a 120-second command deadline.
Retrying with a 30-minute deadline reused the cache and compiled the
native library. The smoke example required the current production
`TerminalGridAppearance` arguments and shared visual token imports;
these were repaired without changing the production renderer.

All four runs exited successfully: Ghostty and Alacritty, each with
the Devin replay and synthetic mixed-width box fixture. Each run covered
a single pane, an expanded sidebar, a horizontal split, and a vertical
split (16 scene checks in total). At 200% DPI, measured viewport sizes
were 110x31, 85x31, 60x37, and 89x12 cells respectively for both engines.
The DirectX readback measured identical table border pixel coordinates
in the corresponding scenes; no full-image equality is claimed.
This is hidden-window renderer acceptance, not live terminal input,
clipboard, Host/PTY integration, or a shipping application build.

## Remaining gates before any live backend/default switch

1. The native GPU grid/viewport fixture passes with both engines.
   Repeat acceptance through the new shared VtScreen facade, including
   theme, selection, split panes and real live session input.
2. Verify native range/rectangle selection and measured pointer routing
   in real Windows windows. Complete mouse button chords where the
   platform supports them and the legacy inner split preview; physically
   validate the integrated edge-scroll timer and selection gestures. Profile actual
   dual-engine memory, search and rendering cost.
3. Verify routed native press/repeat/release, mouse and focus reports in
   real Windows sessions, extend OS activation and focus handoff coverage,
   and add explicit unsafe-paste confirmation UI.
   Retain Host effects/OSC52 policy; separate historical replay from live
   PTY replies. Kitty clipboard MIME grants are not enabled.
4. Compare the same recorded ANSI stream and geometry across Alacritty,
   Ghostty, and Classic; test reconnect, split UTF-8, CJK, IME, TUI and
   PowerShell/Codex/Claude Code on Windows.
5. Verify full GPUI builds and platform packaging, then add an explicit
   engine selector with a safe rollback. The local checkpoint gates
   restore on version, exact session generation and cursor; do not make
   the native format a Host wire protocol.
6. Evaluate shared mobile/Classic bindings only after desktop parity.

The DLL and library tests cover version/geometry, split UTF-8/ANSI,
alternate screen/reset, physical grid/color/style/cursor, subsequent
frames and resize, scrollback limits, scroll round trips, input modes,
native incremental search, and compatible visible-only grid search.
The phase 9 Ghostty library suite passed 39/39 tests, including native
repeat/release, generation fencing, ASCII commit preservation, focus
reports and right/middle/hover encodings. The complete feature-enabled
GPUI cargo check passed in 30.96 seconds. The feature-enabled Windows
Debug application linked successfully in 6m 40s (138,654,720 bytes).
Terminal and VT regression groups also passed 109/109 and 26/26 (groups
partially overlap the Ghostty suite). This EXE has not been installed or packaged. These checks are not
live GPUI acceptance.

## Phase 10: isolated Windows Host acceptance

The phase 9 Debug application was launched with the visible Ghostty
experiment enabled and a disposable Runtime Host, private Native state
and temporary workspace. The installed compatible CLI was used with
an explicit isolated runtime directory, never the user's live Host.
All 14 existing real Host/CLI contracts passed, including real PowerShell
34-byte CJK/emoji roundtrip, two independent PTYs, private relay reconnect,
and bounded background ANSI/alternate-screen output. Only one visible
Native subscription was observed: the background PTY load is NOT proof
of a second rendered viewport or proof of the selected backend.

The phase 10 debug-only `GPUI_GHOSTTY_DIAG` probe records the visible
primary pane's output cursor, native backend flag, ready flag, successful
themed grid projection count, marker presence Boolean and alternate-screen
flag. It never logs terminal text or credentials. The opt-in
`--native-ghostty` harness requires native projection, a scoped test marker
and actual new Host output before/after reconnect. For a foreground ANSI
load it also requires the visible native screen to report alternate-screen
mode and reach the real primary output cursor.

Phase 10 library tests passed 40/40, including consecutive native
drag-edge ticks and stale-output cancellation. The Python acceptance
probe tests passed 18/18, including rejection of fallback, stale cursor,
missing marker and no native projection. Complete feature-enabled cargo
check passed. Physical IME and pointer input still require acceptance.

The new phase 10 Windows Debug application built in 2m 31s. Strict
`--native-ghostty --native-reconnect --native-load-seconds 10
--native-load-style ansi` acceptance passed 16/16 real Host/CLI contracts.
The actual visible primary screen reported native=1, ready=1, marker=1,
18 themed projections initially and 24 after the private relay restarted.
Both real PTYs completed the bounded ANSI load; the primary Ghostty
screen observed alternate-screen mode and reached cursor 20109 with
45 themed projections. Only the primary pane was rendered/observed;
the second PTY was a background output producer.

A separate strict real `less.exe` run passed 15/15 contracts. The isolated
240-row document was opened, navigated to the end and back to the top,
then exited to its original cmd Shell. Real redraw deltas were 2984,
2263 and 2087 bytes; the Shell completion sentinel proved restoration.
The primary Ghostty screen reached Host cursor 10631 with 26 themed
projections. The pager keys were written via the authenticated scoped
Host CLI, not through physical Windows keyboard events. The disposable
test processes were cleaned up by the harness.

The interactive desktop same-position cursor probe passed, but actual
physical pointer/IME, live agent TUIs, legacy inner-split interactions,
signed SDK packaging and default engine selection remain outstanding.

## Phase 11: Windows native input acceptance

Added an opt-in `--native-windows-input` fixture to the existing isolated
Host acceptance harness. The disposable foreground GPUI window is
checked against its process, exact workspace argument, HWND, modifier
state and DPI before test input. PowerShell computes the complete Base64
of each received line, preventing echoed commands, missing first characters
or duplicated Unicode commits from passing. No production Host, clipboard
or user IME settings are accessed.

Initial attempts to locate a colored output band via desktop capture did
not establish a safe mouse hit. A keyboard-only attempt without a verified
Terminal focus did not receive the expected acknowledgement. The new
debug-only marker paint probe successfully reported a clipped GPUI grid
cell, but Windows WindowFromPoint did not identify that screen point as
belonging to the disposable window. The strict global mouse mode refused
to click. This is an unresolved physical pointer/desktop hit limitation,
not a verified Ghostty rendering failure.

With explicit `--native-window-message-focus`, a scoped WM_LBUTTONDOWN/UP
pair was delivered only to the owned HWND at the measured painted cell.
Subsequent real Win32 SendInput down/up packets produced exactly 13 ASCII
characters and 18 UTF-8 bytes of Traditional Chinese in the original
PowerShell PTY. The second PTY output cursor remained unchanged. All
15/15 isolated Host/CLI and Windows input contracts passed in the final
run. This validates native Win32 input delivery and Unicode packets, not
manual physical mouse gestures or a real Zhuyin IME composition session.
The input probe regression suite passed 20/20, including exact
acknowledgement and native INPUT ABI tests. Feature-enabled cargo check
passed in 24.69s; Debug EXE build succeeded in 2m 50s.

Still outstanding: physical mouse/drag/wheel and actual IME candidate
composition acceptance, live Codex/Claude TUI sessions, legacy inner
split interactions, signed SDK packaging and the default engine switch.

## Phase 12: signed Windows SDK, portable preview and agent TUI acceptance

The original official x64 1.0.2 ZIP and its .minisig were checked against
the Ghostty public key documented at https://lib.ghostty.org/vt/installing.html.
Both the archive signature and trusted-comment signature verified using
Python cryptography 46.0.7. This was not an Authenticode signature of Alera.
The pinned archive hash remains
`f16ec4c167631e7feb24b9793d1f4b8e9b922e959c900dee984b111bb94a8fa8`.

The manual Native preview packager now inspects the actual x64 PE import
directory. When ghostty-vt.dll is imported it requires the pinned
`-GhosttySdkArchive`; it extracts only the verified DLL, PDB and license
beside AleraNative.exe and records SDK identity in edition.json. Supplying
an SDK for an unrelated binary or omitting the required SDK is rejected.
The final-link exporter also requires the signed-version archive, checks
the exact linked import-library hash, omits the unnecessary Ghostty static
archive and adds the DLL, symbols and license to kit-manifest.json and
sha256sums.json. The finalizer checks the declared runtime is covered by
the kit integrity manifest. Phase 13 adds an explicit local-only Ghostty preview mode to the
release builder; the ordinary production mode remains unchanged.

Local-only Debug preview ZIP SHA256:
`424244d8dc9c34d2d69d92b79095c55d305f92cb6c34b5a1c6428e7e8fcd5ca3`.
The archive was extracted and launched with Ghostty SDK paths removed
from PATH. Exact packaged member hashes, missing SDK refusal and wrong
archive refusal passed. No existing installation was replaced.

The installed Codex CLI 0.174.0 and Claude Code 2.1.331 were exercised on
real disposable Host PTYs using the extracted Native EXE. The harness
uses an empty temporary user config, dummy local-provider credentials,
loopback endpoints, disabled nonessential traffic and no submitted prompt.
This is not an OS-enforced network sandbox or a logged-in model test.
Codex startup emitted 5161 new bytes, 17 themed projections initially and
22 after exit. All 13/13 isolated contracts passed. Claude first-run
theme chooser emitted 3370 bytes with 15 initial and 21 final themed
projections. The first-run exit confirmation required two Ctrl-C events
within one Host write; the original Shell restoration sentinel and native
frame catch-up succeeded after this correction. No real account login,
model turn or generated tool command was requested. Claude's logged-in
conversation and streaming output remain untested. The final combined
Codex then Claude run in one disposable primary PTY passed all 14/14
contracts (27.032s, exit 0), including both Shell restoration sentinels
and native projection catch-up: Codex 17 to 25, Claude 30 to 36.

The small real MSVC link fixture `tool/release/fixtures/ghostty_vt_link_probe.rs`
was built with rustc --print link-args and save-temps. Export produced 28
hashed kit files (17 copied explicit linker inputs). Independent verification
and relinking with MSVC 14.51 and Windows SDK 10.0.26100.0 succeeded.
The relinked 133120-byte fixture loaded the bundled DLL without Ghostty
SDK PATH entries and reported version 1.0.2. This is a real import-library
and final-link contract test, NOT a full optimized Alera half-build.
All five modified/new packaging scripts parsed successfully. The existing
Python load probe suite remained 20/20. The first final-link attempt
found generated PowerShell regex replacement syntax errors; these were
repaired and the fixture reran successfully.

No main merge, production signing, deployment or release publication
has been performed. Physical drag/wheel, real Zhuyin IME composition,
the old internal split and a full optimized Ghostty final-link release
remain pending, as does the default engine switch.

## Phase 13: integrate the explicit local-only Release/Final-Link mode

`tool/release/release_gpui_final_link.ps1 -NoPublish -GhosttySdkArchive <pinned zip>`
now opts into the Ghostty build. The main checkout, pinned source commit,
reviewed release tools, and same-source CLI rules remain in force. This
preview has a distinct version/name, SDK-digest receipt cache and
native Cargo target, and cannot use the public publisher or replace an
existing archive. An explicitly verified shared Classic archive can
still supply identical CLI bytes. The ordinary coordinated desktop
publisher refuses the preview identity.

The import library is extracted from the pinned official archive into
a fresh private directory, checked against its known digest, and linked
with `--features ghostty-vt-experiment`. Both the original and relinked
EXEs must actually import ghostty-vt.dll. The preview archive validator
checks the exact signed-version DLL, PDB, license and import library bytes
and their hash records, not merely the presence of metadata.

The unchanged normal release contract suite passed 36/36. The new
`test_ghostty_vt_final_link_preview.ps1` suite passed 18/18 with the real
SDK, real MSVC fixture, verified shared CLI bytes, independent relink and
DLL load without Ghostty SDK PATH. The suite rejected public/replacement
preview modes, an unrelated SDK, reuse of an import directory, missing
DLL, tampered DLL and consumption by the ordinary coordinated publisher.
All release scripts remain local and no publication occurred.

The coordinated Classic/GPUI publisher contracts passed another 21/21
checks (75 total across the three separate release suites). The isolated
working tree then completed a full Windows x64 optimized Rust 1.98.0
GPUI build with the Ghostty feature in 8m08s. The Release EXE measured
91,325,952 bytes and its actual PE import directory contained
ghostty-vt.dll. The original ordinary MCP session became unavailable,
but the build process and retained Cargo log were confirmed, and a
managed verification command waited for successful completion.

The real Release linker invocation exported 405 explicit inputs into
a full kit with 467 hashed files, with no finished UI EXE inside the
ZIP. Local fixture archive size: 301,219,006 bytes, SHA256
`41555a9b7b9e17c271a956428e90886dbf0c400aed00f5f4017e7c733685a5ca`.
Every archive hash and pinned SDK member passed verification. Independent
extraction and MSVC 14.51 / SDK 10.0.26100.0 relinking succeeded:
91,322,880-byte AleraNative.exe, SHA256
`7b97c40bc3e69ff62b67cfb46ba5bda768f6762fe53d8b39728272dc5ca24fa3`.
The relinked binary also imports ghostty-vt.dll. With Ghostty SDK
directories removed from PATH, the extracted Release application
launched and passed 13/13 isolated real Host/CLI contracts, including
34-byte CJK/emoji PowerShell roundtrip, second-PTY isolation, sustained
64KiB+ output and private stream reconnection.

This was a working-tree acceptance artifact with an explicitly fake
zero commit identity and the previously validated compatible Runtime
CLI, not a publishable same-source production build. Release omits the
debug-only projection counters; the opt-in environment was set and
the bundled DLL imported, but the strict native-render frame gate
was not run on the optimized binary. No commit, main merge, installation
replacement or publication occurred. Legacy inner split remains a
preview that swaps the active dock session on focus; its missing native
pointer routing was inspected but not modified during the full build.
Physical mouse/IME and default backend selection remain outstanding.

## Phase 14: legacy Terminal preview interaction

The legacy inner split remains a passive second preview with an explicit
header focus swap, rather than becoming a second concurrently writable
Workbench pane. The preview now uses the same measured physical-cell
hit testing, word/cell/rectangular selection, selection highlighting,
copy and native history scroll as the primary Ghostty grid. It supports
the existing clipboard-on-select setting and an explicit header copy
action. Drag-edge scrolling is bounded by the existing 80 ms timer.
Mouse-up in padding or outside the preview completes only the gesture
belonging to that preview; moving into padding disarms edge scrolling.
No TUI mouse report is emitted from the unfocused preview, even when
the underlying application enables mouse tracking. To interact with
the background application, click the preview title to swap it into
the active pane.

The painted preview captures the full Host identity and grid revision,
viewport offset and geometry. Old hit regions are refused after a
focus swap, output/geometry change or recycled Host session. Duplicate
active/secondary indexes are excluded. Pending keys, IME composition
or an unreleased TUI pointer capture prevent the focus swap or drag
reassignment. Completed selection remains associated with its original
Host target, not the physical pane location. Separate modern Workbench
splits retain their existing input ownership.

The terminal_panes group passed 5/5, including two new regression tests:
exact secondary identity fences and Ghostty native preview selection,
independent history, focus swap and passive mouse routing. The full
Ghostty-filtered library group passed 41/41 (one overlapping test).
The full GPUI feature-enabled check with workbench-graph-smoke passed,
including the final padding release/motion follow-up (exit 0), and
Git diff --check passed. This is source-level
and real SDK coverage, not a physical mouse or final EXE acceptance
of the updated preview. Actual Win32 drag/wheel and Zhuyin composition
remain pending, along with the production default-engine switch.
No commit, merge, installation or publication has been performed.

## Phase 15: actual painted legacy preview interaction

Added an opt-in debug Workbench smoke suite (ghostty-legacy-preview).
Only that isolated fixture displays and activates its window; it uses
the real Ghostty SDK, disposable Host snapshots, actual row and header
bounds and production GPUI event listeners. No production settings,
Host writes, OS clipboard changes or global mouse injection occur.
The first attempted patch did not apply and was replaced by a separate
smoke module. The full Debug build succeeded in 3m55s and all five
interaction contracts passed with exit code 0:

- Exact six-cell drag selects SECOND, without affecting primary focus.
- A three-line wheel event scrolls the secondary history alone.
- Edge autoscroll preserves the original selection; mouse-up outside
  the grid stops the timer and completes the gesture.
- Double-click selects the native word.
- The painted focus header swaps exact Host identities, retains the
  original selection, restores the primary terminal input focus and
  queues no PTY writes.

The existing real Workbench transcript suite was rerun twice with the
same newly linked executable: Ghostty visible opt-in and Alacritty
fallback opt-out. Both passed all eight reported paging/ownership
contracts (16/16 combined), including legacy and modern split history.
Git diff --check exited 0 (existing CRLF conversion warnings).

These are real rendered-window event-dispatch tests, not physical
Win32 mouse injection. The next default-selection gate remains actual
Zhuyin IME composition/candidate commit and cross-pane focus isolation,
plus an explicit fallback test; don't silently change the default
production backend until those are verified. The opt-in engine and
local-only Release packaging remain unchanged. No commit, merge,
deployment or production release has been performed.

## Phase 16: Terminal IME handoff and callback fixture

The Workbench now uses a shared busy-input guard for switching Host
tabs and mixed/legacy Terminal panes. Provisional IME text, queued
or in-flight input and an unreleased TUI pointer capture prevent the
handoff. Re-selecting the same live Host while busy no longer clears
preedit. Pointer focus changes use the guarded activation path; the
unfocused primary pane cannot regain its input on mouse-up. Native
text commits require an active window and the exact logical input
focus. A blur clears only the losing input and asks Windows to cancel
only if that input still has marked text. The native sink also
preserves the IMM-supplied UTF-16 selection inside the marked span.

The new opt-in debug suite ghostty-ime exercises actual GPUI native
input handler callbacks with two Ghostty-backed disposable snapshots.
It verifies marked Zhuyin, caret location, blocked Host/pane handoff,
exact once-only final candidate routing to the original queue owner,
rejection of old-pane callbacks, cancellation, and secondary commit.
It holds the production input queue locally during acceptance; there
is no Runtime bridge and no real PTY writes. The fixture is not a
physical Windows IME keystroke/candidate-generation test and must
not be reported as such.

The installed Windows language list includes zh-Hant-TW; no IME
settings were changed. A full build attempt produced no output for
approximately 4m38s while other Cargo jobs and lightweight system
queries were also stalled. Only the owned build session was stopped.
Git diff --check subsequently succeeded (existing CRLF warnings).
New IME source and smoke changes remain pending compiler/runtime
acceptance. The default remains Alacritty unless Ghostty is explicitly
enabled; no commit, merge, deployment or publication has occurred.

## Phase 17: validated IME callbacks and candidate-default backend

Resumed phase 16 after the earlier host I/O stalls. Cargo verbose logging
eventually reached the cached dependency fingerprints. The first full UI
check found one stale reference to focus_primary_mixed_terminal in the
sidebar path-drop action (E0599). That action now shares the guarded
Terminal handoff and refuses a drop while provisional or queued input
belongs to a Host. No other Cargo job was terminated.

The independent startup policy in ghostty_backend_policy.rs passed
8/8 native Windows rustc tests, including non-Unicode flags. The existing
default feature list is unchanged. The new explicit local-only Cargo
feature ghostty-vt-default-preview enables ghostty-vt-experiment and
selects the visible native engine when neither environment override is
set. ALERA_GPUI_GHOSTTY_VISIBLE=1 explicitly opts into native rendering;
ALERA_GPUI_GHOSTTY_VISIBLE=0 disables it, except that the existing
ALERA_GPUI_GHOSTTY_MIRROR=1 can independently retain the shadow mirror.
An explicit mirror-only flag selects shadow mode; malformed flags
without an enabled override fail closed to Alacritty. Authoritative
Host snapshots still gate native initialization, and the preserved
Alacritty screen still handles native backend failures.

The complete Debug application built with
ghostty-vt-default-preview,workbench-graph-smoke in 3m52s (exit 0).
The real GPUI ghostty-ime fixture no longer forces its backend.
Both the compiled default (no environment flags, native visible=true)
and ALERA_GPUI_GHOSTTY_VISIBLE=0 (visible=false) passed all five
reported contracts: actual startup backend, local marked phonetic
text and UTF-16 caret, guarded handoffs and exactly-once candidate
commit to the primary Host, delayed old-pane callback rejection
and cancellation, and exact secondary commit. Native Windows
conversion mode was true during both runs. These are actual
EntityInputHandler callback tests, not physical Zhuyin keystrokes
or Windows candidate-list generation. The fixture holds the production
queue and does not write to real PTYs.

The same newly linked candidate executable passed the painted legacy
preview suite (5/5), both transcript suites (8/8 each), and the strict
real Host acceptance with --native-ghostty --native-ghostty-default
--native-reconnect --unicode-shell-gate (15/15, exit 0, 21.074s).
That new Python switch strips both inherited overrides, yet the actual
native projection gate reported native=1, ready=1, marker=1 with
12 frames initially and 18 after private stream reconnect. The real
PowerShell 34-byte UTF-8 CJK roundtrip, second-PTY isolation, >64KiB
stream and original PTY survival passed. Existing Python load probes
passed 20/20. Across independent suites this is 74 successful reported
checks/tests, not a count of unique source functions.

The working tree is still isolated. Candidate-default behavior is
verified in a Debug build; normal release builds and existing installs
remain unchanged. Physical Windows IME candidate generation, a
fresh optimized default-candidate final-link package, and the
production default-feature/release decision remain pending. No
commit, merge, production deployment or publication occurred.

## Phase 18: default-preview Release final-link identity and acceptance gates

The local-only Release builder now accepts -GhosttyDefaultPreview in
addition to -NoPublish and the pinned -GhosttySdkArchive. This selects
ghostty-vt-default-preview instead of ghostty-vt-experiment. Existing
opt-in preview identity and plan backend field are preserved. A default
candidate uses a distinct version suffix "-default", archive name and
receipt cache suffix, and manifest ghosttyVt.selection="default-preview".
Both modes keep the existing SDK digest and exact member validation.
Wrong startup-mode metadata/version combinations and ordinary publisher
consumption are rejected. The kit README describes an explicit Alacritty
rollback; the DLL remains mandatory because of the PE import table.

The isolated small real MSVC final-link fixture passed 23/23 checks for
each mode (46/46 total), including cross-mode receipt/kit rejection and
pinned DLL validation. The normal GPUI release contract suite passed
36/36 and the coordinated desktop suite passed 21/21. Python probe
regressions passed 23/23, including three added tests which reject wrong
backends, stale native frame counts, stale cursors and missing markers.
These are 126 reported release/probe checks, not 126 distinct functions.

Only the local default-candidate feature permits the optimized binary
to retain a narrow, opt-in Ghostty themed projection counter and
diagnostic. The general queue diagnostics remain Debug-only. In Release
the native diagnostic requires both the opt-in environment and a valid
bounded fixture marker; it emits only cursor, numeric projection count,
backend/readiness and Boolean marker/mode flags, never PTY text or
credentials. The new Python --native-ghostty-fallback gate requires the
actual preserved Alacritty grid (native=0, frames=0, ready=1, marker=1)
at a fresh Host cursor before and after private stream reconnect.

The isolated full optimized candidate build reuses the Phase 13
dependency target cache, with its own verified SDK import directory,
link log and output kit. A local working-tree fixture is not an official
same-source release. Full candidate linking, complete archive extraction
and both real Host modes remain pending until that build succeeds.
Physical Windows Zhuyin candidate generation remains pending; the
previous actual GPUI callback acceptance remains valid. No production
default-feature change, commit, merge, install replacement or publication.

### Phase 18 continuation: actual Windows candidate gate and host I/O

Added the opt-in --native-zhuyin acceptance mode to the real Windows
input harness. It requires a measured painted cell and scoped HWND
focus, verifies the disposable foreground process before every key,
requires an already-active Taiwan keyboard layout, and never switches
the user's input profile. Standard Zhuyin phonetic key events are sent
only to that owned fixture. A fresh focused, nonempty terminal preedit
callback and candidate commit must be observed; the original disposable
PTY must return exactly the UTF-8 acknowledgement for U+4F60, with
no cancelled prefix or duplicate commit. The second PTY cursor must
stay unchanged. This is synthetic OS key input exercising real IME
conversion, not a human keyboard test or candidate-list screenshot.
New regression checks reject stale/unfocused/empty preedit and longer
or duplicated candidate acknowledgements. Python probe tests passed
25/25 and git diff --check passed.

Both logical/physical same-position Windows cursor readiness probes
succeeded. The first real Zhuyin run timed out waiting for the isolated
Host control file (25s), before any keys were sent. Added a bounded
5..120 second Host startup option, with 90s default for local candidate
and IME runs (normal runs remain 25s). The second attempt obtained the
Host control file, then timed out creating the isolated Terminal
(20s CLI deadline), again before any IME input. Neither attempt proves
physical IME candidate generation. No system IME setting was changed.

The ongoing optimized Release build has compiled the library and
reached the UI compiler warnings, with no observed compile errors or
successful completion yet. A read-only disk sample measured E: queue
40 and D: queue 15 with 4% host CPU load; a later sample showed
E: queue 25 and D: queue 18. The Rust process resumed CPU activity
but remained strongly I/O constrained. The managed local verification
operation ghostty-phase18-full-candidate-verify waits for the exact
owned build and verifies the successful Cargo log before exporting
the complete default-preview kit, verifying every archive hash,
extracting/relinking independently, and running both strict real-Host
backend gates. At the end of this turn neither operation had completed.
The original Release cache and production installation were preserved.
No commit, main merge or publication occurred.

### Phase 18 continuation: bounded build retry and actual IME isolation

The previous full optimized build hit its exact 30-minute managed
process deadline (exit 1), not a compiler error. The separate verify
operation correctly refused to export stale executable/link inputs:
the retained log lacked a successful Cargo completion. A new managed
operation ghostty-phase18-candidate-release-retry1-complete was started
with an actual 7200000 ms (120-minute) deadline, not clamped. It uses
the same pinned Rust 1.98.0 Release profile, offline dependency target,
verified SDK, distinct private import directory and separate log/kit
directory. Its pipeline requires successful Cargo completion and actual
Ghostty PE import before exporting, independently verifying/relinking
and exercising both Host backends. No optimized candidate success had
been observed as of this entry.

The isolated test harness now gives candidate Host startup and setup
CLI operations separate bounded deadlines (90s by default, configurable
5..120s with a 20s minimum for setup CLI); ordinary runs keep the
original 25s/20s defaults. It emits phase-only setup progress and never
retries a possibly accepted PTY creation. First UI projection readiness
can use the same bounded startup allowance; subsequent fresh markers,
reconnect and exact candidate acceptance are unchanged.

Temporarily copying the identical fixture CLI to the OS temp volume
(with SHA256 verification) allowed both PTYs to be created, but the
GUI still timed out in its initial projection gate. Staging the already
validated Phase 17 Debug UI, CLI and Ghostty DLL together in a unique
OS temp directory (all three hash-verified, no install change) resolved
that load failure: three separate runs proved actual visible Ghostty
output, measured cell geometry and scoped Win32 HWND focus. Original
files were not moved, and the disposable copies were cleaned up.

Added a best-effort read-only IMM compatibility query confined to the
owned foreground fixture and bounded numeric callback diagnostics.
The actual Taiwan-layout fixture reported mode=imm_native, but
phonetic virtual-key input yielded focused_preedit=0, focused_commit=2,
unfocused_terminal=0, other_input=0, empty=0. A retry with Set-1 physical
scan-code SendInput packets (rather than virtual-key or Unicode
packets) reproduced the identical counts. Both stopped before candidate
confirmation. Thus native window/PTY rendering and focus are proven,
but Windows phonetic preedit/candidate generation is NOT validated.
An active Taiwan keyboard layout plus IMM native status does not by
itself establish the selected TSF Bopomofo profile. Investigate that
profile and GPUI platform IME dispatch rather than weakening the
acceptance gate. No user input-method setting was changed. These
diagnostics are metadata-only. The latest Python tool regression
suite passed 29/29. No Rust source was changed during the running
Release build; no commit, merge, install replacement or publication.
