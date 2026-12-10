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

### Phase 18 continuation: independent Windows IME comparison

The 12:25 Debug candidate (SHA256
`8728d9ae5464a60ab6c7ae9ef51b9c565f55f1ed5a72514f500de714bec0a4ed`)
proved its actual Ghostty grid and isolated dual PTYs. Physical scan-code
SendInput reached the focused terminal, but same-thread TSF identified
ASUS Bopomofo (langid 0404, active and native) with two ASCII commits and
zero preedit events. Candidate confirmation was not reached.

The separate `tests/native_win32_ime_baseline.py` fixture, launched with
GUI Python and redirected diagnostic output, succeeded with the same
active ASUS profile and native mode. Standard Windows EDIT received one
composition start, two nonempty preedit messages, zero ASCII commits,
then cancellation and a fresh exact single-character Han candidate
(U+4F60) with one IMM result. The focus guard was corrected to compare
numeric process/thread IDs individually: this host's pywin32 returns a
list rather than a tuple. No layout change or foreground-policy bypass
was required.

This excludes a general inability of this TIP to handle the tested
synthetic scan codes; it does not yet identify the precise GPUI platform
defect or establish that every human input path fails. A custom HWND
comparison and the GPUI-style local HIMC association cycle are provided
as optional baseline variants; their actual runs were blocked before
keys by Windows foreground policy and are not counted as passes.

An additional isolated-only subclass observer now records a fixed
vocabulary of native HWND message classes before forwarding every
message unchanged. It requires both isolated-input and TSF trace
environment flags, current foreground ownership, and a focused terminal
paint, and detaches on WM_NCDESTROY. It never logs actual input text or
key codes. The strict IME harness reports installation and fresh message
counts, distinguishing OS delivery from GPUI's marked-text callback.
The Python regressions passed 37/37 and the standalone Windows Rust
contract passed 5/5; a full Debug rebuild and real HWND trace are required
before diagnosing or altering production input dispatch.

### Phase 18 continuation: actual native HWND delivery

The 14:19 Debug candidate (SHA256
`9cd09c8926abb9a230ffdd24f8dd30c127aee9ddfa919d236667a15a08662354`)
passed real Ghostty paint, dual PTY setup, owned HWND focus, and observer
installation. The strict physical scan-code probe again stopped before
candidate confirmation: active ASUS Bopomofo in native mode produced
two ordinary native keydown messages and two ASCII WM_CHAR messages;
no native composition messages and no focused preedit callbacks.
The observer was installed before input, so this is not missing
instrumentation. Ghostty rendering is not the failing stage.

Both independent custom HWND comparisons now passed with the same
active ASUS profile: the plain window and the local disassociate /
IACE_DEFAULT reassociate cycle each received two VK_PROCESSKEY messages,
one composition start, two nonempty preedit events, no ASCII characters,
and exactly one native U+4F60 result after cancellation and recomposition.
The cycle alone does not reproduce the GPUI failure. This does not yet
establish which application/platform interaction is responsible.

Added an optional `--gpui-pump` comparison, restricted to the owned
custom HWND, using the pinned GPUI paint/input PeekMessage masks, a
normal unfiltered queue drain, and no-state-change ToUnicode before
translation/dispatch. Verified Windows SDK flags and the host's MSG ABI.
Both launches were blocked by Windows foreground policy before keys;
the pump variant is NOT yet a real IME pass. The existing candidate with
DirectComposition disabled passed initial native rendering but lost
foreground before sending input, so that comparison is also inconclusive.
A proposed disposable PE-subsystem experiment was denied by the
workspace policy and was not performed. No source or installed binary
was changed by that denied operation.

Latest Python regression suite passed 38/38. Preserve the actual
candidate and all strict focus/PTY gates. No production input-route fix,
new release, merge, or system input-method changes in this round.

### Phase 18 continuation: standalone GPUI input acceptance

Added `examples/native_ime_smoke.rs` and a guarded real Windows driver
`tests/native_gpui_ime_smoke.py`. The standalone binary uses the same
pinned GPUI Kit and native observer but no Alera Host, PTY or Ghostty
runtime. The actual Console-subsystem Kit-only binary passed the ASUS
Bopomofo probe (SHA256
`e50c238b1db7c5148c260fad29aba0b4e79e56eef5bf5c69c9e17a0b8c8bac59`).
It received VK_PROCESSKEY, native composition start/update/result/end,
cancelled to an empty value, then committed exactly U+4F60.

The expanded standalone executable (SHA256
`32d2aa2473b3650d3481784fb298738ec46cb4feabfebf1ad025ac84108c9fe5`)
passed all three real variants: Kit Input, the actual production
QuickOpenInput Terminal capture, and the same capture with delayed
logical focus. The last variant also observed IME context inactive /
active messages. All three produced real marked text, cancellation
without a leaked prefix, and one exact committed Han character. Thus
the pinned GPUI backend, Console subsystem, 1px capture and simple
delayed focus each work in the isolated comparison. The remaining
difference is in the complete workbench/runtime/focus path; the exact
cause is not yet established.

Added explicit `--native-physical-focus` for the full-workbench A/B.
The strict Zhuyin CLI requires exactly one explicit focus mode, the
exact measured painted cell, and rejects keyboard-only fallback.
The physical attempt reached real Ghostty frames and measured marker
geometry but stopped at the WindowFromPoint ownership check (target
reported occluded). No mouse click or key injection occurred. Do not
count this as an IME failure or weaken foreground/hit guards.
The latest Python load-probe suite passed 40/40. No production input
routing, system IME setting, official installation or release changed.

### Phase 18 continuation: nested focus and live Workbench comparison

Added the nested parent focus / absolute 1px capture variant, using the
same scoped posted mouse down/up as the Workbench. Actual Windows native
IME acceptance passed twice, including after requiring the native result
message. Candidate SHA256
`3eeaefb392967de44cb3964a8580db5892b4a2aa2fdbf1575fec7b5c7d8e365e`.
The active ASUS profile produced context inactive/active, PROCESSKEY,
real marked text, cancellation to empty and exactly one U+4F60 commit.

With the previous full Workbench candidate, omitting only the external
IMM status diagnostic still resulted in two ordinary keydowns and two
ASCII WM_CHAR commits with no preedit. The external query is therefore
not required to reproduce the failure. Explicit physical focus now uses
physical Win32 cursor/hit APIs, exact HWND ownership, per-monitor DPI
awareness, and one down/up batch. Actual hit comparison returned
dpi_awareness=2 logical_owned=0 physical_owned=0; no cursor move/click
occurred. This remains a blocked focus comparison, not IME evidence.

The existing debug-only ghostty-ime Workbench scenario now has an
explicit token-guarded live variant: no injected EntityInputHandler
callbacks, no real Host, no persistent settings/session store, two
actual Ghostty screens, exact primary queue target, and unchanged
secondary input. The external driver requires real OS preedit and result,
cancellation, exact single candidate, and a clean scenario exit. This
isolates complete UI/queue behavior from normal runtime initialization.
The complete debug candidate built successfully (161.826 seconds,
SHA256 `8a1de5e93d0a13ecdae657cf0ce258ec3b11964090cf73f7d4e4b62b76ce32b0`).
The live Workbench scenario established the focused terminal, observer,
native ASUS profile, and empty queue. The first physical phonetic key
produced an ordinary keydown and ASCII WM_CHAR rather than composition;
the fixture then lost foreground and stopped. No real Host was involved.
The normal runtime/notification initialization is not necessary to
reproduce the observed ASCII-only delivery. This is not a successful
candidate commit or proof of the exact cause.

An additional byte-identical standalone image-name comparison used a
temporary alera-gpui-desktop.exe, verified against the original SHA256.
It reported native=false at the readiness observation, then context
inactive/active, and stopped before sending keys. The name comparison
is inconclusive until the same active native profile is proven after
context initialization. The installed app and system IME settings
were not modified.

Latest Python regression suite: 41/41 passed. No production input routing
fix, merge, release, or deployment in this round.

### Phase 18 continuation: executable identity isolated; real PTY gate passes

The standalone fixture now waits for three consecutive focused native-mode
samples before announcing readiness. Added an opt-in read-only existing
TSF thread/document/context/view/status snapshot. It resolves
TF_GetThreadMgr from the already loaded msctf.dll, avoiding an unavailable
msctf.lib import library; it does not load or activate a text service.
Both fixtures reported active ASUS Bopomofo and identical owned writable
transitory contexts.

Same-directory, byte-identical image-name matrices (2026-12-08) established
the decisive difference on this Windows/ASUS profile. Standalone hash
`fe692ea4fbe26c9cc96eed2dde937090e82a7530ef8a8f7a3638986f3310fac8`;
complete Debug Workbench hash
`e45ba168eec3cbfd4f8974af61db8773a286befe6863943aad17f4d18732df6e`.
Both matrices produced the same outcomes, in order:

| Disposable basename | Standalone | Complete Workbench |
| --- | --- | --- |
| native_ime_smoke.exe | PASS | PASS |
| alera-gpui-desktop.exe | ASCII instead of preedit | ASCII instead of preedit |
| AleraNative.exe | PASS | PASS |
| native_ime_smoke.exe (repeat) | PASS | PASS |

All successful Workbench variants verified real OS composition, cancelled
prefix absence, exact single U+4F60 in the original terminal queue and
unchanged secondary input. This isolates the observed failure to an
image-name-dependent behavior in the current Windows/IME environment,
not a Ghostty rendering or Workbench input-routing defect. The underlying
TIP or Windows compatibility policy is not identified; do not generalize
to other IMEs, machines or all physical human input.

Real Host/CLI/PTy acceptance then used the same Debug Workbench bytes
staged as the shipped basename AleraNative.exe in a disposable directory.
CLI SHA256
`f0ac73d8e8d75f4ae83393303b1005709ae1733e9989af4c17ae1ebb8c49dca2`
and SDK DLL SHA256
`45e329af07f076808694cb82aea44495a7bf72cba94d7217b288a2b7dedf29f3`
were verified before and after copying. No overrides selected the backend.
Operation ghostty-canonical-name-real-pty-zhuyin-20261208 exited 0
in 41.671 seconds: all 14 contracts passed, including actual native
preedit, exact UTF-8 U+4F60 acknowledgement in the original real PTY,
cancelled prefix absent, visible native Ghostty projection and unchanged
secondary PTY cursor. No direct Unicode packet substituted for composition.

Release acceptance now explicitly requires the shipped basename for
--native-zhuyin. Filename diagnostics remain available separately through
native_gpui_ime_smoke.py --image-name-matrix. The guard checks the basename;
the caller must still hash-verify the disposable candidate and its sidecars.
No installed binary, system IME settings, or production input routing
changed. The exact packaged Release build still needs its own acceptance;
the successful candidate was a Debug build using the packaged filename.

### Phase 19: optimized candidate acceptance and exact paint target

The previous independently relinked optimized AleraNative.exe
(SHA256 `458a40aaa43b03b0894b429529d12297055314a335efa00c67d38580054cf745`)
was retested with the canonical basename, verified CLI and pinned DLL.
The actual isolated Host, both PTYs and the native Ghostty grid initialized
successfully (native=1, ready=1, frames=10, cursor=1652, marker=1).
The legacy Release had no exact painted-cell trace and its independent
pixel-band search found zero matching pixels. The strict test stopped
before sending any key. This is a blocked geometry measurement, not
evidence of failed Release IME composition.

The same bounded, clipped paint-cell diagnostic used by Debug is now
available to the local `ghostty-vt-default-preview` optimized candidate,
and requires both the explicit native-input trace opt-in and the owned
test marker. Ordinary Release does not compile this diagnostic. All
isolated Windows input acceptance modes explicitly enable the trace.
No terminal contents are logged, and the existing HWND/foreground and
exact measured-cell checks remain intact.

The pinned SDK archive and actual private MSVC import library were
rechecked (import SHA256
`718a83dc52aeb5a4b4638c4fedee6010956783a4c2b28151d39729f0c1c2b227`).
The actual default-preview final-link contract suite passed 23/23,
including independent relinking, DLL validation and loading without
SDK PATH; this small contract fixture is not the full UI executable.
Python regression suite passed 43/43; scoped git diff --check passed.
The latest full optimized UI build was restarted with the geometry
diagnostic, reusing the Rust 1.98.0 x64 Phase 13 dependency target.
Managed operation `ghostty-canonical-release-paint-build-20261208`
exited 0 in 882.572 seconds with 41 compiler warnings. Fresh optimized
EXE size 92,730,368 bytes, SHA256
`3f1431d8d0f69c9b243953d335af7c32a7029defdcfee57f65fa575c3837bb2e`.
Verified the exact paint-cell and native IME observer markers in the
new executable. The existing portable packager produced
`target/ghostty-canonical-release-20261208/AleraNative-ghostty-1.0.2-default-ime-20261208-windows-x64-preview.zip`
(44,834,933 bytes, SHA256
`4105be35af7a2d9c3b2e5969c2250c8dafcf4ade0a2bc13d531ad82308caee01`).
Independently verified all eight ZIP entries' CRCs and the extracted
EXE, compatible fixture CLI, and pinned Ghostty DLL SHA256 identities.
The local preview uses the existing compatible CLI, not a newly built
same-source official release.

Actual extracted optimized candidate acceptance
`ghostty-canonical-packaged-release-zhuyin-20261208` exited 0 in
41.538 seconds: all 14 real Host/CLI contracts passed. The default
Ghostty grid projected actual PTY output without SDK PATH or backend
overrides, measured the clipped input cell, and received genuine Windows
ASUS Bopomofo preedit and commit through the scoped fixture HWND.
Cancelled input was absent; the original PTY acknowledged the exact
three UTF-8 bytes of U+4F60, and the second PTY cursor stayed unchanged.
Sustained output exceeded 64 KiB without resync. No direct Unicode
packet substituted for composition. The prior geometry blocker is
resolved for this optimized preview. No merge, publication, or
installation change.

### Phase 19 continuation: packaged reconnect and concurrent output

Re-extracted the same verified preview ZIP. The EXE, CLI and pinned DLL
hashes matched the prior optimized acceptance. The scoped relay restarted
and both PTYs survived, with Ghostty still selected. Initial concurrent ANSI
load attempts completed only the background PTY. The original polling
read only the newest 64 KiB and could not distinguish missing markers
from a generator that never started.

The harness now requires contiguous raw Host cursor pages, strict Base64
byte counts, no truncation or rewind, and independent fresh start/end
markers for each PTY, including markers split across pages. The foreground
generator had not emitted its start marker: the Unicode fixture had left
an interactive nested PowerShell running, expanding the next child's
double-quoted command. The Unicode fixture now returns to the original
cmd shell and proves readiness with a fresh cmd-only completion marker.
No production parser or input dispatch changed.

All 47 Python probe regressions passed. The actual re-extracted optimized
preview passed all 17 isolated Host/CLI contracts in 21.613 seconds
(operation ghostty-phase32-shell-restored-packaged-ansi-reconnect).
Both PTYs completed the 10-second ANSI load with continuous cursor
evidence (20,485 and 20,088 bytes respectively); the primary visible
Ghostty projection caught up to cursor 26027 with 39 successful frames.
Measured load elapsed 11.3 seconds; Native RSS grew 5.7 MiB
(89.4 to 95.1 MiB) and consumed 0.27 CPU seconds. Only the primary
viewport was verified visible; background PTY completion is not proof
of a second rendered viewport. The compatible fixture CLI is unchanged.
No official release, installed application, or shipping default changed.

### Phase 20: device-local startup engine preference

Native Terminal Settings / Advanced now offers Automatic, Ghostty and
Alacritty. The independent native-terminal-engine-v1.txt state file uses
bounded strict parsing, a compare-and-set lock, atomic replacement and
readback. The older native-settings-v1.json remains unchanged and the
preference is not part of Classic, Host MCP or portable settings.
Automatic preserves the build's current default. A non-Ghostty build
always selects Alacritty; malformed saved state fails closed without
overwriting its contents. Existing diagnostic environment overrides
retain precedence for a valid preference.

The Workbench resolves one immutable startup policy before opening the
window and reuses it when changing workspace. Saving only changes the
next-launch preference, not live terminal parsers, Host PTYs or session
ownership. Native failure can still fall back independently per screen.
The application must not automatically restart or terminate the Host
when the preference is saved.

Windows standalone Rust policy/store tests passed 12/12 with ordinary
configuration and 12/12 with default-preview features. The Python load
probe suite passed 48/48; the complete feature-enabled GPUI cargo check
passed in 3m 44s. The live Dock restart/snapshot regression is added but
not yet executed. The new GUI itself still requires a real click, save,
restart and fallback acceptance on a freshly linked candidate.

The isolated Host probe supports --native-engine-preference alacritty
with --native-ghostty-fallback, and ghostty with --native-ghostty.
These runs seed only the disposable Native state, clear both environment
overrides, require the selected backend to paint real PTY output, and
check that startup did not rewrite the saved file. To prove the Ghostty
opt-in independently of the compiled default, use an experiment build
without ghostty-vt-default-preview. For rollback use a default-preview
build. No official executable or installation was switched.

### Phase 21: painted engine settings and same-Host restart acceptance

The isolated debug Workbench now passes all seven steps of the engine
settings GUI suite. It scrolls the actual catalog viewport before clicking
the painted controls. Alacritty, Automatic and Ghostty were selected using
real button events, not by directly calling the save handler. The existing
Ghostty parser, PTY identity, cursor 11 and output stayed unchanged.
A stale click was rejected and read back the other writer's saved value;
the subsequent retry succeeded. The legacy settings file and fixture Git
index remained unchanged. No Host input was emitted.

Two separate real Windows Host runs each passed 15/15 contracts: saved
Ghostty to Alacritty (cursor 7639, native=0, frames=0), and saved Alacritty
to Ghostty (cursor 7089, native=1, frames=17). In each run the same Host
and both original worker/shell identities survived a process restart, with
nondecreasing authoritative Host cursors and fresh visible primary output.
The restart changes only the disposable preference file after the owned
Native process exits; this is not a graceful-close or two-visible-pane
render acceptance. Both diagnostic environment overrides were removed.
The 50 Python regressions passed. A first run had succeeded at engine
switching but failed temporary log cleanup due to a Windows inherited
stderr handle; the pipe collector removes that disk-handle inheritance,
and the complete reruns exited successfully.

These tests used a feature-enabled debug candidate and compatible isolated
Host CLI, not a new shipping package. The compiled default remained the
preview default. The ordinary non-Ghostty build and explicit opt-in
without the preview default are separate build gates.

### Phase 22: ordinary-default explicit opt-in and independent split projections

The feature-enabled debug candidate was built WITHOUT
ghostty-vt-default-preview in 4m 05s. Automatic correctly kept Alacritty
(cursor 5995, native=0, frames=0). Restarting only that disposable Native
process with a saved Ghostty choice selected Ghostty (cursor 8698,
native=1, frames=14), preserved the Host and both original workers, and
passed all 15 real Host/CLI contracts without diagnostic backend overrides
in 19.759 seconds (ghostty-phase36-automatic-to-explicit-opt-in).

The split probe seeds two existing authenticated Host triples in the
ordinary saved workbench layout; it cannot create or clone a PTY. Opt-in
debug diagnostics sample both distinct visible pane indices together,
reporting only native/ready/alternate flags, cursors, projection counts
and owned/foreign marker flags. Independent fresh themed grid projections
and simultaneous alternate-screen state are required. This is not pixel
readback or a two-pane keyboard/focus acceptance.

The first split run exposed an error in the harness's cmd /L arguments:
the primary marker command used a zero step and kept emitting output.
That run is discarded; its owned temporary processes were cleaned up.
The corrected one-iteration command is not allowed to pass on input echo.
A raw-byte continuity and size gate initially also rejected repeated
markers; both ConPTY streams can redraw the same completed marker. The
final gate requires bounded contiguous raw bytes, a returned cmd prompt
after the last marker and a stable authoritative cursor on consecutive
reads, followed by fresh independent pane projections. All 54 Python
probe regressions passed.

The full corrected split run
(ghostty-phase36-two-visible-native-panes-stable-shell) exited 0 after
22.768 seconds, passing all 17 real Host/CLI contracts. Both 10-second
ANSI generators completed (11518 and 11471 bytes, 11.9 seconds elapsed).
Native RSS grew by 0.7 MiB, with 2.00 CPU seconds. Each Shell returned a
bounded 570-byte delta, including two occurrences of its own marker,
and a stable cursor. Final paired native cursors were 17739 and 347791;
frame counts advanced from 20/10 to 57/47. Both alternate screens had
been active simultaneously and both returned to their normal screens.
The final stream diagnostics showed two active tabs, zero pending
subscriptions and an empty queue with stable cursors. No official release,
installed executable, user preference, or shipping default changed.

### Phase 23: independent Windows split pixels and focus (incomplete)

The opt-in dual-input fixture now prepares two harmless PowerShell
Read-Host scripts in the disposable workspace. It requires independently
colored compact bands in actual in-memory desktop pixels, verifies the
exact owned foreground HWND and client hit, and only then sends targeted
focus messages and Win32 Unicode/Return packets to the primary, secondary,
and primary panes. Each round requires an exact fresh Base64 PTY
acknowledgement, contiguous raw cursor pages, unchanged other-PTY cursor,
and the focused pane's updated native frame. No screenshot is saved.

After recovering from an MCP error before command admission, the Windows
interactive-desktop preflight and all dual-PTY ANSI load gates succeeded.
Three attempts at actual band recognition failed before any keyboard
events. In the final diagnostic run
(ghostty-phase38-dual-host-vs-pixel-color), both original PTYs emitted
their exact expected RGB SGR sequence and one 16-cell marker in
581-byte deltas. Both native cursors caught up (18467/348372; frames
74/64). The captured 1502x1039 foreground frame contained zero matching
pixels for either band; the nearest max-channel distances were 96/78.
This is not evidence that keyboard focus or the Ghostty renderer is
correct or incorrect. The root cause remains unresolved.

The next diagnostic candidate traces only marker-cell style, clipping,
background draw presence and coordinates, behind explicit debug-only
isolated fixture flags. The Python suite passed 57/57 and Rust formatting
parse and diff whitespace checks passed. The updated candidate still
needs a completed build and a real repeat of the pixel gate. No production
behavior, installed program, user settings, or main branch was changed.

Phase 23 follow-up: the diagnostic candidate built successfully in 3m 16s.
Both exact Host SGR colors were present in the native row models and
visible, unselected GPUI background draw commands. At 125% DPI the
painted cells mapped to screen points inside the owned window and monitor,
but both logical and physical hit tests failed to identify that HWND.
MSS saw neither expected color, and Pillow's exact HWND capture returned
black pixels. A temporary topmost experiment did not resolve the issue;
the original layer was restored and the workaround removed. The actual
desktop pixel gate remains failed; the cause of the capture/hit-test
discrepancy is not proven.

An explicitly separate --native-dual-painted-focus mode verifies the
measured clipped cell geometry, without claiming desktop pixel acceptance.
It sends targeted messages only to the foreground disposable HWND, and
still requires the exact owned foreground process for every keyboard
packet. The first primary-pane round passed with an exact nine-byte
acknowledgement and unchanged secondary PTY cursor in
ghostty-phase39-independent-painted-focus. Windows then reported another
foreground application and the guard aborted before round two. No attempt
was made to force focus back. The secondary and return-to-primary rounds
remain unverified. The latest geometry check also rejects older valid
paint evidence superseded by a clipped or invalid paint. No production
behavior or installed program was changed.

Phase 23 focused-input completion: the subsequent isolated run
(ghostty-phase40-dual-painted-focus-retest) exited 0 after 61.458 seconds,
passing all 19 Host/CLI contracts. Primary, secondary, then primary again
each acknowledged exactly nine UTF-8 bytes, with the other original PTY
cursor unchanged each time. The concurrent ANSI load and independent
native projections also passed. Both PTYs remained active and the final
stream diagnostics had zero pending subscriptions and an empty queue.
All 58 Python regressions passed before this run. This certifies scoped
window-message focus and Win32 keyboard routing, not actual desktop
pixel readback or a physical mouse click.

An independent temporary Win32 GDI calibration window was created and
closed without any input injection. It did not acquire foreground or
receive a paint callback; its client GetPixel failed. This is an
inconclusive calibration, not evidence of a Ghostty rendering defect.
A separate read-only Windows desktop check confirmed WinSta0, Default
thread/input/foreground desktops, input-desktop access, and the same
active console session (1). The pixel gate remains separate and failed.

The prior independently relinked Release candidate was also tried as a
single-pane control (ghostty-phase40-prior-release-pixel-control). Its
Host and both PTYs were created, but Native stream initialization timed
out before any pixel or input gate. This result is inconclusive and does
not establish a renderer regression. No installed executable was
changed. A merge-tree precheck of the committed feature branch against
main found no textual conflicts; this is not an integrated build or
approval to change the shipping default.

The final strict pixel-only retry
(ghostty-phase41-strict-dual-pixel-retest) again passed the dual ANSI
load, independent native projections, exact SGR colors and clipped
background draw evidence, but failed the desktop pixel/physical HWND
gate. The user explicitly deferred this gate for the current merge.
The test remains available, strict, and reported as unverified; do not
interpret the merge as pixel acceptance or a change of shipping default.
