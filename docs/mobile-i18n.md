# Mobile I18n migration

Mobile now resolves English, Traditional Chinese, Simplified Chinese and Japanese using the same locale choices and script-before-region rules as Classic. The phone-local `alera.mobile.appLanguage` preference is independent of Host and cloud configuration. The app-level Flutter locale and Material/Cupertino/widgets delegates control all routes; language changes keep the existing navigator and connections. Shared Management UI reads that app locale, rather than overriding it with the platform locale. Unsupported system languages and unrecognized stored values fall back to English/system respectively. The locale preference loads asynchronously at startup and saves before publishing a new locale.

## Migrated surfaces in the first slice

- Host home list, empty/loading states, connection status, host actions.
- App settings top-level entries, language selection, editor tab size, theme, and autosave tiles.
- Hosted PR list/detail/CI/preview, binding and native diff entry, comment compose, tasks, pagination, and location entry. Provider titles, paths, branch names, bodies, and log/RPC data remain unchanged.
- Existing shared Management Agent labels use the app-selected locale.

The mobile translation catalog is authored in the topic files of `mobile/l10n/mobile_strings/`, English source templates with ordered zh-TW, zh-CN and ja-JP values, mirroring the shared management dictionary convention. `mobile/lib/src/app/localization/mobile_strings.dart` is generated from them; `mobile/l10n/readme.md` says how to add a sentence. `MobileText` and `mobileText` translate only explicit UI templates; insert user/provider values once through named placeholders. Missing translations intentionally fall back to the English source. The mobile localization tests check nonempty four-language entries, placeholder parity, and literal localization calls on the migrated screens. They do not imply complete coverage of every app screen.

## Automation detail and policy

- Automation detail actions, prompt preview, empty and fallback labels, tag editing, and the policy dialog use the four-locale catalog. Automation names, prompt bodies, variable names, and raw Host results retain their original values.
- The catalog list, state filters and cards, run/pause decisions, and import/export dialogs and feedback are localized. The raw state/value tokens, user text and JSON stay unchanged across locales.
- The automation editor translates labels, policy and schedule options, target fallbacks, and validation in place. Stored state, selected schedule and target IDs, typed prompts, and Host names are unchanged.

## Second slice: workspace and file navigation

- Workspace section navigation, list grouping, sorting, pin/active labels, view options and row controls.
- Explorer navigation, main menus and actions, folder display modes, sort and type/name/extension filters, folder places, filename search, cache and paging states, and common file-action dialog labels.
- Text search, query controls, path filters, search statistics, result location and navigation, local history and favorites. Locale switching preserves query text, loaded results, and selected folder display mode.

The catalog now has 443 source templates (253 added). Coverage tests also inspect these ten workbench presentation files. Some specialized file operation confirmations, error messages, file viewer/editor controls, and other subpages remain untranslated.

## Third slice: editor, file viewer and primary Git views

- Main editor toolbar, save/discard confirmation, draft status, cursor position, find/replace bar, language-navigation menu and file viewer actions, preview and copy/move/recovery confirmations.
- Shared Git patch controls and common states, native revision patch file navigation, Git history list/graph scope, paging and commit actions, stash list/manager/preview and common confirmations, and source-control staging/selection controls.
- User text, paths, branch names, commit and stash messages and original patch bytes remain unchanged. Widget tests exercise dirty editor and patch filter preservation on live locale changes. English remains the fallback for unmigrated labels.

The catalog now contains 820 source templates (377 added in this slice); literal-call and placeholder checks cover eleven additional presentation files. Some specialized Git, LSP/editor, nested repository, confirmation and error surfaces are not yet fully migrated.

## Fourth slice: terminal, Agent and workspace tabs

- Main terminal composer, draft editor, sent-input history, output search, shortcut controls and connection/restore states. Workspace tab creation, navigator, strip, side-panel navigation, pending Agent request safeguards and tab actions/close confirmations.
- Agent dashboard main controls and actions, launch dialog, history search and historical message viewer, and Context summary controls. Provider names, tab titles, terminal output, commands and conversation messages remain unchanged.
- Locale-switch widget tests preserve attached terminal identity, raw draft and selection without writes or extra attaches, and loaded historical conversation/query without extra search/read requests.

The catalog now contains 1,135 source templates (315 added); literal-call coverage extends to 19 additional presentation files. Specialized terminal display/key settings, Agent recovery/batch tools and some error/status strings still need migration. No Host protocol change is necessary.

## Fifth slice: pairing, accounts, Host settings and updater

- Pairing scanner/manual offer/confirmation/failure states, countdown and device name; account sign-in/enrollment/removal, notification categories, cloud origin editor and validation; Host rename, dashboard, workspace directory, archive policy, default Agent profile, status hooks, CLI/skill tools and restart confirmations; update prompt and download actions.
- Preserve original pairing JSON, Host and device names, account identifiers, URLs, provider data and raw diagnostic details. Locale changes do not submit a pairing request, persist an edited cloud origin or open a download. Existing connection and mutation paths remain unchanged.
- Catalog now contains 1270 source templates (135 added). Literal-call checks cover 14 more presentation files and escaped apostrophes. Regression: 63 tests passed; targeted Dart analysis: 19 files, no issues.

## Sixth slice: advanced settings and diagnostics

- Terminal display preview, draft controls and custom shortcuts; AI dictation engine/location/model and credential settings, remote/online processing consent descriptions and recording controls; quota selection, provider/CCS settings, counters and reset confirmations; configuration synchronization review actions and comparison captions; diagnostics/log export and privacy labels.
- Keep recognition locale, user/provider/model identifiers, credentials, configuration values and diagnostic payloads unchanged. Locale-switch tests preserve the unsaved terminal display draft and the selected speech recognition locale without saving settings.
- Catalog now contains 1486 source templates (216 added). Literal-call checks cover 18 more presentation files. Selected regression: 79 passed, 1 skipped, 0 failed; targeted Dart analysis: 23 files, no issues. Fixed an existing quota navigation test by scrolling its target into view before tapping.

## Seventh slice: Agent batch management and session recovery

- Localized selection counts, filter hints, completion feedback, interrupt review and receipts, verified tab lookup, profile selection and recovery notices. Host identifiers, account labels and request payloads remain unchanged.
- At 320 logical pixels with 1.25 text scaling, switching to Traditional Chinese preserves filtered selections. Switching to Japanese after an unconfirmed resume keeps retry unavailable until lookup. Reopening recovery and switching languages preserves the pending mutation ID without issuing another request.
- Added 46 templates for a total of 1532. Targeted analysis passed for six Dart files. All 40 tests across five suites passed.
- A preliminary scan for literal Text, tooltip, hintText and labelText values flagged 60 workbench files. This is a review list and may include intentional identifiers or miss dynamic strings.

## Eighth slice: file inspection and language navigation

- Localized Git blame, latest revision, file history with parent comparisons, branch comparisons, file and folder properties, and language navigation results. File paths, commit data, media identifiers and source text remain unchanged.
- Added a widget test that filters partial results in English and switches to Traditional Chinese and Japanese while checking the path and one-based coordinates.
- Added 128 templates for a total of 1660. Eight suites passed all 127 tests. Analysis of nine Dart files passed after adding braces around the unknown-date fallback.

## Ninth slice: transfers, branch selection and conflict drafts

- Localized single and batch uploads, file and ZIP export, branch selection and switching, the nested Git conflict editor, commit comparison and its status filter. Added 163 templates for a total of 1823.
- Locale changes preserve branch filtering and conflict drafts. An unconfirmed upload remains blocked after a locale change without sending another request.
- The branch test client now declares its lack of committed AI review support. At 320 logical pixels and 1.25 text scaling the file count overflowed by 40 pixels. Placing the count below the filter fixed the overflow at the original test size.
- All 194 tests across 12 suites passed. Targeted Dart analysis passed for 13 files.

## Tenth slice: branch management and nested Git

- Localized branch management, nested history and comparison, remote synchronization, local and remote tags, and stash actions. Branch names, object IDs, paths, and user messages retain their original values.
- Added 261 templates for a total of 2084. The four revision kinds have individual diff labels covered by literal catalog checks.
- At 320 logical pixels and 1.25 text scaling, changing locale preserves the stash query and both selected entries, including a filtered entry. The fake client receives no mutation before confirmation and then receives the two reviewed object IDs.
- All 159 tests across eight suites passed. Targeted analysis passed for nine Dart files.

## Eleventh slice: nested repository operations

- Localized nested source control, staging and submodule confirmations, staged commit review, file history and HEAD blame, integration and recovery. Added 242 templates for a total of 2326.
- At 320 logical pixels and 1.25 text scaling, switching to Traditional Chinese preserves a commit draft containing literal braces. Switching the open confirmation to Japanese updates its labels while preserving the repository and draft. The fake client receives exactly one commit to the nested repository after confirmation.
- All 159 tests across eight suites passed. Targeted analysis passed for eight Dart files.

## Twelfth slice: workspace Git operations

- Localized sync, checkout, refs, integration, archive export, AI review and commit screens. Added 223 templates for a total of 2549.
- Switching from English to Japanese keeps the prepared AI review and agent selection. The test client records one preparation and zero runs. The checkout test now checks for a list before selecting the last one.
- All 105 tests across ten suites passed. Targeted analysis passed for eleven Dart files.

## Thirteenth slice: file navigation and editor dialogs

- Localized the workspace file picker, desktop navigation and confirmation states, folder creation and Go to Line. Added 39 templates for a total of 2588.
- Switching to Japanese after submitting an out-of-range line updates the error without clearing the input. Correcting the line to the upper bound clears the error.
- All 158 tests across six suites passed. Targeted analysis passed for seven Dart files.

## Fourteenth slice: file viewer and navigation components

- Confirmed that file details, upload, export and the viewer already use the catalog. Localized in-file search, the local outline, content locations, Host image previews, directory breadcrumbs and Markdown heading warnings. Added 30 templates for a total of 2618.
- Switching from English to Japanese preserves the search query and second match. Next match wraps to the first result after the switch.
- All 153 tests across eight suites passed. Targeted analysis passed for nine Dart files. The viewer suite passed again after removing unrelated formatting changes.

## Fifteenth slice: directory selection, batch operations, ZIP and media

- Localized the destination folder picker, batch rename, batch review and results, ZIP creation and extraction, and media playback. Confirmed that batch upload already uses the catalog. Added 114 templates for a total of 2732.
- At 320 logical pixels and 1.25 text scaling, switching from English to Japanese preserves the reviewed ZIP destination and an archive name containing literal braces. The fake client receives one review and one creation with the exact original filename.
- All 138 tests across seven suites passed. Targeted analysis passed for ten Dart files.

## Integration with main

- Preserved the live Quick Open index refresh and lazy Git comparison list while retaining the localized labels and narrow-screen layout. Integrated 19 additional catalog templates (18 from main plus the stale file-list notice), for 2751 total.
- Merge validation: 60 Dart files passed targeted analysis and 352 regression tests passed.

## Sixteenth slice: workspace management and recovery

- Localized creation, archive and restoration, sleep, deletion, rename, tag management, manual ordering, workspace action menus and recoverable files, including batch confirmation and results. Added 110 templates for a total of 2861.
- Changing the locale while the sleep confirmation is open updates the labels and preserves the selected workspace. Confirmation remains explicit.
- All 130 tests across seven suites passed. Final targeted analysis passed for 13 Dart files. The sleep and order suites passed again (11 tests).

## Seventeenth slice: workspace selection and search replacement

- Localized parent workspace selection, section assignment/creation/deletion and errors, content-search failure states, and replacement preview, apply and undo confirmation/results. Added 65 templates for a total of 2926.
- Replaced raw section-save and invalid-search error text with localized user messages.
- Dart formatting completed for six touched Dart files. No test suites were run in this slice.

## Eighteenth slice: editor feedback and autosave

- Localized text-editor navigation errors, save outcomes, and autosave/conflict status. Editor snackbars now translate catalog messages; save failures show a localized retry instruction. Added 17 templates for a total of 2943.
- Dart formatting parsed the catalog and editor screen. No test suites were run in this slice.


## Nineteenth slice: workbench localization audit

- Localized existing terminal/history navigation and status, partial Git stage/restore controls, and new text-file creation. Error notices now give retry guidance while preserving exception details in warning logs. Added 55 templates for a total of 2998.
- Dart formatting completed for the touched files. No test suites were run in this slice.


## Twentieth slice: remaining workbench controls

- Localized attachment sources, Agent-terminal close and workspace selection, and Git merge confirmation labels. Added 4 catalog templates for a total of 3002.
- Dart formatting completed for the touched files. No test suites were run in this slice.


## Twenty-first slice: project management localization

- Localized project browsing, selection/sleep/removal, cloning, remote folder selection, and project configuration. Replaced thrown-error text with actionable localized notices while retaining exception logs. Added 70 templates for a total of 3072.
- Dart formatting completed for the touched files. No test suites were run in this slice.

## Twenty-second slice: chat editing and queue localization

- Localized message editing, queued-message controls, and history-edit status, including attachment counts and recovery guidance. Dynamic server error details remain visible. Added 26 templates for a total of 3098.
- Dart formatting completed for the touched files. No test suites were run in this slice.

## Twenty-third slice: shared search and dropdown localization

- Localized default search fields, clear control, filtered select title, and empty-result state. Added 2 templates for a total of 3100.
- Dart formatting completed for the touched files. No test suites were run in this slice.

## Scheduled slice: mobile workspace panel and Git diff

- Localized workspace-panel controls and fallback states plus the desktop-tab Git diff shown on mobile: area and context controls, retry/status/error text, and the changed-file picker. Search can match the localized area label without changing the original area value, path or selection.

## Scheduled slice 6: editor and workspace draft reconciliation

- Localized visible Find and Replace guard messages and workspace-creation rejection while retaining Host error text as a substitution. Kept the editor’s internal save exceptions internal rather than adding unused dictionary entries.
- Localized the in-progress review-tab closure text. Mounted locale tests verify that switching languages neither reruns workspace creation nor applies a stale replacement.

Remaining work includes a full localization audit and device acceptance.

## Legacy tab recovery and verification copy

The editor and Git Graph tab wrappers translate unavailable/error/Retry copy without rewriting the original error detail. Cached read-only list verification uses localized human scope names without touching cache identity or actionable state. Regex capture help renders its four literal syntax tokens via template values; locale changes preserve the replacement draft and expansion toggle. The literal localization-call catalog check now scans the whole mobile library rather than a list of already migrated files. This is a catalog coverage guard, not a proof that all uses of plain Flutter Text are localized.
