# Native document preview

Windows backend shared by desktop frontends. Uses the system file association
resolver, read-only COM preview handlers, and explicit fallback outcomes.
It never changes Windows handler registration or removes the Mark of the Web.

## Process ownership

- `PreviewWorker` launches a trusted helper or desktop self-dispatch on a
  supervisor thread; `dispatch_worker` runs before normal app startup.
- The frontend owns a hidden clipping `PreviewAnchor` on its UI thread.
  The helper owns a separate STA window and the COM handler. The host must
  show the anchor only after READY, hide it before changing view/overlay,
  and retain it until the worker reaches a terminal status.
- Startup has a 20 s default deadline; resize has a 3 s deadline; close
  attempts graceful unload then reaps the helper. Rapid viewport changes
  coalesce to one in-flight resize. A blocked or crashed helper never
  causes termination of the shared Office application.
- Missing handlers, marked/invalid files, activation failures and worker
  failures are returned to the existing platform fallback. Non-Windows
  does not activate this backend.

## Verification

```powershell
cargo test --manifest-path native_preview/Cargo.toml
python native_preview/qa/make_fixtures.py
cargo run --manifest-path native_preview/Cargo.toml --example preview_smoke -- native_preview/target/native-preview-smoke
cargo run --manifest-path native_preview/Cargo.toml --example worker_smoke -- native_preview/target/native-preview-smoke
```

The Windows smoke uses synthetic DOCX and XLSX files. It checks real COM
handler discovery, DoPreview, child HWND creation in a separate process,
coalesced resize, unload, cancellation, no residual child, missing handler,
Mark of the Web rejection, process exit and simulated blocked activation
and resize. The smoke uses hidden test windows; it does not verify visual
pixels, focus, actual Workbench dialogs, or DPI changes.

## Frontend status

GPUI Explorer opens a native read-only legacy file tab after the association
probe succeeds. The existing text editor remains authoritative. The main
executable self-dispatches the helper; no separate GPUI helper package is
required. The preview viewport is positioned by a GPUI canvas using physical
pixels and clipped client bounds. The host hides the anchor on known dialog
and sheet layers and workbench modal state; a 50 ms status monitor only asks
for repaint when worker or overlay state changes. Native document tabs are
not restored automatically across application restarts. The established
platform-open confirmation remains the fallback for unsupported files.

GPUI cargo check passed. Visible Workbench acceptance, all popup/menu
occlusion and focus behavior, split-pane/different-DPI tests, Quick Open and
other file-entry routes, and localization are still pending. Do not merge/release this experimental branch before visible QA.

Classic uses the same Rust supervisor through a versioned C ABI DLL. CMake
builds and installs the DLL and worker beside the application under
`resources/alera-preview`. The runner maps Flutter view IDs to the actual
view HWND and resolves the helper only from its own installation directory.
The Dart widget is used only for the original unsupported-file error path;
missing DLL/handler or any worker failure returns the original fallback.
PDF/image/Markdown viewers retain their existing routes. The 100 ms Dart
visibility lease pauses the anchor for inactive modal routes, clipped or
covered viewports; the native timer closes expired leases after 2 seconds.
Custom non-hit-testing overlays and visible multi-view/DPI/focus behavior
still require actual Classic Workbench acceptance.

Classic C ABI and Flutter smoke commands:

```powershell
cargo build --manifest-path native_preview/Cargo.toml --locked --lib --bin alera-native-preview-worker
python native_preview/qa/classic_bridge_smoke.py
flutter test test/widget/workspace_native_document_preview_test.dart
```

The DLL smoke exercises the real installed Word and Excel handlers,
separate worker PID, resize, visibility, cleanup, missing handler, rejected
marked/missing file and lease expiration. Flutter tests cover the channel
routing, modal hiding and disposal, but do not prove native pixels are visible
inside the complete running Classic application.

## Isolated GPUI Workbench acceptance

Generate the existing synthetic Office fixtures, then build the debug-only
Workbench smoke feature and run it without loading the real workspace,
session storage, tray or CLI:

```powershell
python native_preview/qa/make_fixtures.py
cargo build --manifest-path desktop_gpui/Cargo.toml --features workbench-graph-smoke --bin alera-gpui-desktop
$env:ALERA_GPUI_NATIVE_PREVIEW_SMOKE = '1'
$env:ALERA_GPUI_NATIVE_PREVIEW_FIXTURES = (Resolve-Path native_preview/target/native-preview-smoke).Path
# Run the built alera-gpui-desktop.exe from the configured Cargo target directory.
```

This scenario checks real child HWND creation and a separate worker PID,
modal visibility and resume, replacing DOCX with XLSX, returning to the
existing text editor, reopening and closing native document tabs, and the
original platform-open dialog for an unregistered handler or marked file.
It is not a pixel-by-pixel screenshot test. The smoke switch is inactive in
release builds. GPUI and Classic keep an already-visible preview clipped to
the new anchor while the worker acknowledges a valid resize, avoiding a blank
flash during search-panel layout changes. An initially hidden or paused
preview remains hidden until the current size is acknowledged. Real overlay,
invalid geometry and document-switch protections remain unchanged. Word
navigation starts only after the current size is acknowledged.

### Large document previews

Office containers do not use the editor's text-size limit. The worker reports
its validated local source size before COM activation; the supervisor uses one
bounded deadline from spawn (45 seconds up to 1 MiB, 60 up to 8 MiB, 90 up to
32 MiB, 120 above 32 MiB). These are time budgets, not document size limits.
Explicit timeout overrides remain fixed. The original trust checks and 750 ms
cancellation grace period are unchanged. Both frontends report the actual
preview error; the Classic v1 ABI remains compatible, with an optional
`alera_preview_failure_reason` export for detailed failure codes.

To exercise a real large Word document with generated, non-sensitive content:

```powershell
python native_preview/qa/make_fixtures.py --large
cargo run --manifest-path native_preview/Cargo.toml --locked --example worker_smoke -- native_preview/target/native-preview-smoke
cargo build --manifest-path native_preview/Cargo.toml --locked --lib --bin alera-native-preview-worker
python native_preview/qa/classic_bridge_smoke.py
```

### Document content search (DOCX / XLSX)

Classic and GPUI share the same local read-only OOXML parser and hidden search
worker. Click Find in document or use Ctrl+F while the application has keyboard
focus. Enter/Find submits a literal query, Aa toggles case sensitivity, F3 /
Shift+F3 move between returned hits. The panel shows paragraph or sheet/cell
location, highlighted surrounding text, total occurrences, and the first 300
matches (no silent truncation of the total). Closing or changing the document
cancels its job. Classic uses optional ABI v1 search start/poll/cancel exports;
no changes to the original preview ABI are required by older runners.

The parser itself does not automate Office or reposition its HWND; optional
Word-only UI Automation navigation is described below. It reads Word
paragraphs, tables, headers/footers and notes, or Excel stored cell values,
including rich shared strings, without evaluating formulas or formatted numeric
values. Legacy .doc/.xls and PDF/PPTX are not enabled in this search panel.
The parser does not extract ZIP entries, execute macros, follow external links,
or allow DTDs. Limits: 2 GiB package, 12,000 entries, 32 MiB per XML part,
96 MiB cumulative XML, 1 MiB text block, 256 query characters, 45-second
cooperative parser deadline and 50-second process watchdog. Image data is not
read by search. A limit is reported as an error, not a successful partial count.

Run `python native_preview/qa/document_search_smoke.py` after building the
native worker and DLL; it exercises both real entry points, hashes of source
files, Unicode, multiple sheets and security/lease behavior. The opt-in GPUI
Workbench smoke now also exercises search while a native preview is visible.

### Experimental Word preview navigation (UI Automation)

Word's native preview on the tested Windows/Office installation exposes a
TextPattern. Its FindText method fails with E_UNEXPECTED; do not call it.
The optional Word-only navigation worker instead matches an exact unique
source snippet in the rendered DocumentRange, reconstructs the character
endpoints, verifies the full prefix and matched range, and checks a visible
bounding rectangle after ScrollIntoView. Ambiguous matches, header/footer
hits, unavailable or oversized rendered text, and provider failures leave
the original search result panel usable. The tested provider did not confirm
native text selection, so Alera does not invoke it. Instead, a successful
Word location briefly marks the verified visible text with a translucent
yellow layer, without changing the document. Excel's
preview explicitly denies programmatic cell access, so it is never moved by
the Word navigation worker.

### XLSX cell context

For a verified cell, both frontends provide **Copy cell reference**. This
copies a quoted, absolute worksheet reference (for example
`'Sales 2026'!$B$8`) for Excel's Go To dialog (Ctrl+G / F5).
Sheet-name apostrophes are escaped, malformed names and out-of-range
coordinates are rejected, and copying does not move the native preview,
open Office, or change the workbook. Hidden sheets may need to be unhidden
manually in Excel before Go To can reach them.

Both frontends offer View cells on a verified spreadsheet search hit. The
read-only 3×3 grid uses the same bounded OOXML scan as the search, highlights
the matched cell, follows previous/next results across worksheets, labels
hidden sheets, and leaves the existing Office preview intact. Values are
stored values (including formula caches), not formatted Excel rendering;
each context value is limited to 24 Unicode characters. Missing cells are
blank. Duplicate or invalid coordinates keep the ordinary text result
without a misleading grid. No new worker or workbook read is needed when
expanding the grid or stepping through existing matches.

Select any of the nine cells (including blank cells) independently of the
search match. The match remains highlighted and the selected cell has a
separate outline. **Copy selected cell reference** copies only the selected
cell's verified absolute address; selection alone does not write to the
clipboard. Previous/next match, hiding the grid or starting a new search
resets selection to the current match. No new worksheet read or Office
navigation is performed.

Both frontends request a location on first/previous/next result; Locate
allows an explicit retry. The worker is scoped to the active preview child
HWND and validated process IDs, has a single eight-second request deadline
including layout settling and previous-job cancellation. It waits for a
stable visible anchor and screen rectangle, and rechecks the exact rendered
match after scrolling. If top alignment yields no visible text rectangle,
it tries bottom alignment of the same verified range within the original
deadline.
The mark is owned by the isolated navigation helper, clipped to the preview
host, click-through, and nonactivating. It expires after about 1.1 seconds.
It is withdrawn when the range or host geometry changes, on cancellation,
or if UIA stops refreshing its 200 ms lease. A failure to create the layer
does not turn a verified location into an error. The standalone MSVC
worker declares Windows compatibility for layered child windows; GPUI
already embeds the upstream Windows 10 manifest and keeps that resource.
It does not send
global keys/mouse events, and does not invoke Office automation. Closing or
switching the preview/search cancels its job. This remains experimental and
provider-dependent, not an Office-wide compatibility guarantee.

QA: run `python native_preview/qa/uia_navigation_probe.py` for UIA capability
inspection, or append `--native` after building the DLL and worker to exercise
the real Classic ABI. If Cargo uses an external target directory, set
`ALERA_NATIVE_PREVIEW_BINARY_DIR` to the freshly built binary directory.
Debug builds optionally emit provider failure stages (no document text)
when `ALERA_NATIVE_PREVIEW_NAV_DIAGNOSTICS=1`.
The synthetic document has two identical keywords in
paragraphs 110 and 160. The native smoke checks forward/backward navigation,
latest-request-wins replacement, cancellation, hide/resume,
ambiguous/unavailable fallback and unchanged source SHA-256. Set
`ALERA_GPUI_NATIVE_NAVIGATION_SMOKE=1` together with the existing Workbench
native preview smoke environment to exercise GPUI first/next/previous.
Append `--highlight --verify-pixels` to the native Python smoke to verify
the actual composited colors, window ownership, input hit testing, and
highlight cancellation. Pixel sampling is confined to the synthetic
preview's visible window. Run with `ALERA_GPUI_NATIVE_HIGHLIGHT_SMOKE=1`
as well to verify marker creation and retirement in the GPUI Workbench.
The navigation smoke shows only its isolated test window without requesting
focus: UI Automation requires a visible ancestor hierarchy. Ordinary preview
and graph smoke tests remain hidden.
