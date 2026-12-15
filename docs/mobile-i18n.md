# Mobile I18n migration

Mobile now resolves English, Traditional Chinese, Simplified Chinese and Japanese using the same locale choices and script-before-region rules as Classic. The phone-local `alera.mobile.appLanguage` preference is independent of Host and cloud configuration. The app-level Flutter locale and Material/Cupertino/widgets delegates control all routes; language changes keep the existing navigator and connections. Shared Management UI reads that app locale, rather than overriding it with the platform locale. Unsupported system languages and unrecognized stored values fall back to English/system respectively. The locale preference loads asynchronously at startup and saves before publishing a new locale.

## Migrated surfaces in the first slice

- Host home list, empty/loading states, connection status, host actions.
- App settings top-level entries, language selection, editor tab size, theme, and autosave tiles.
- Hosted PR list/detail/CI/preview, binding and native diff entry, comment compose, tasks, pagination, and location entry. Provider titles, paths, branch names, bodies, and log/RPC data remain unchanged.
- Existing shared Management Agent labels use the app-selected locale.

The mobile translation catalog is `mobile/lib/src/app/localization/mobile_strings.dart`, an authored English source-template map with ordered zh-TW, zh-CN and ja-JP values, mirroring the shared management dictionary convention. `MobileText` and `mobileText` translate only explicit UI templates; insert user/provider values once through named placeholders. Missing translations intentionally fall back to the English source. The mobile localization tests check nonempty four-language entries, placeholder parity, and literal localization calls on the migrated screens. They do not imply complete coverage of every app screen.

## Second slice: workspace and file navigation

- Workspace section navigation, list grouping, sorting, pin/active labels, view options and row controls.
- Explorer navigation, main menus and actions, folder display modes, sort and type/name/extension filters, folder places, filename search, cache and paging states, and common file-action dialog labels.
- Text search, query controls, path filters, search statistics, result location and navigation, local history and favorites. Locale switching preserves query text, loaded results, and selected folder display mode.

The catalog now has 443 source templates (253 added). Coverage tests also inspect these ten workbench presentation files. Some specialized file operation confirmations, error messages, file viewer/editor controls, and other subpages remain untranslated.

Remaining migration: file viewer/editor, full native Git/Diff/history views, Terminal/Agent controls outside Management UI, pairing flows, account and Host settings subpages, updater, remaining dialogs, tooltips and error display. Continue to expand the coverage guard. No Host protocol change is necessary.
