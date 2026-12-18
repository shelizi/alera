import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_conflict_editor.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_view_sheet.dart';

import 'dart:io';

import 'package:alera_mobile/src/app/alera_mobile_app.dart';
import 'package:alera_mobile/src/app/localization/mobile_language_controller.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/localization/mobile_strings.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/settings/presentation/mobile_language_tile.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

void main() {
  testWidgets(
    'locale switch preserves conflict draft and original version actions',
    (tester) async {
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      String? result;
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () async {
                    result = await showNestedGitConflictEditor(
                      context,
                      path: 'lib/Cancel.dart',
                      initial: 'initial',
                      ours: 'Cancel',
                      theirs: 'other',
                    );
                  },
                  child: const Text('edit'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('edit'));
      await tester.pumpAndSettle();
      final field = find.byKey(const ValueKey('nested-conflict-editor-text'));
      await tester.enterText(field, 'draft {branch}');
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('draft {branch}'), findsOneWidget);
      expect(result, isNull);
      await tester.tap(find.text('自分側を使用'));
      await tester.pumpAndSettle();
      expect(find.text('Cancel'), findsOneWidget);
      await tester.tap(find.text('結果を使用'));
      await tester.pumpAndSettle();
      expect(result, 'Cancel');
    },
  );
  testWidgets(
    'folder view options follow all four languages without changing selected mode',
    (tester) async {
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      final sheet = WorkspaceDirectoryViewSheet(
        view: const MobileWorkspaceDirectoryView(),
        display: MobileExplorerDisplayMode.grid,
        supportsView: true,
      );
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: Scaffold(body: sheet),
          ),
        ),
      );
      await tester.pumpAndSettle();
      for (final (language, title, display) in [
        (const Locale('en'), 'Folder view', 'Grid'),
        (const Locale('zh', 'TW'), '資料夾檢視', '格狀'),
        (const Locale('zh', 'CN'), '文件夹视图', '网格'),
        (const Locale('ja', 'JP'), 'フォルダー表示', 'グリッド'),
      ]) {
        locale.value = language;
        await tester.pumpAndSettle();
        expect(find.text(title), findsOneWidget);
        expect(find.text(display), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
      await tester.pumpWidget(const SizedBox());
    },
  );

  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
  });

  test('Classic language resolution supports script before region and English fallback', () {
    const system = MobileAppLanguage.system;
    final cases = <Locale?, Locale>{
      null: const Locale('en'),
      const Locale('fr', 'FR'): const Locale('en'),
      const Locale('zh'): const Locale('zh', 'TW'),
      const Locale('zh', 'HK'): const Locale('zh', 'TW'),
      const Locale('zh', 'CN'): const Locale('zh', 'CN'),
      const Locale('zh', 'SG'): const Locale('zh', 'CN'),
      const Locale.fromSubtags(
        languageCode: 'zh',
        scriptCode: 'Hans',
        countryCode: 'TW',
      ): const Locale(
        'zh',
        'CN',
      ),
      const Locale.fromSubtags(
        languageCode: 'zh',
        scriptCode: 'Hant',
        countryCode: 'CN',
      ): const Locale(
        'zh',
        'TW',
      ),
      const Locale('ja'): const Locale('ja', 'JP'),
    };
    for (final entry in cases.entries) {
      expect(
        resolveMobileLocale(system, entry.key),
        entry.value,
        reason: '${entry.key}',
      );
    }
    for (final language in MobileAppLanguage.values.where(
      (value) => value != system,
    )) {
      expect(
        resolveMobileLocale(language, const Locale('fr')),
        language.explicitLocale,
      );
    }
  });

  test('all four language catalogs have non-empty strings and matching placeholders', () {
    final placeholder = RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}');
    List<String> names(String value) =>
        placeholder.allMatches(value).map((m) => m.group(1)!).toList()..sort();
    expect(mobileStrings.length, greaterThan(150));
    for (final entry in mobileStrings.entries) {
      expect(entry.value, hasLength(3), reason: entry.key);
      for (final value in entry.value) {
        expect(value.trim(), isNotEmpty, reason: entry.key);
        expect(names(value), names(entry.key), reason: entry.key);
      }
      expect(translateMobile(const Locale('en'), entry.key), entry.key);
    }
    expect(
      translateMobile(const Locale('zh', 'TW'), 'Author: {author}', {
        'author': '{state}',
      }),
      '作者：{state}',
    );
    expect(
      translateMobile(const Locale('ja'), 'unmigrated literal'),
      'unmigrated literal',
    );
  });

  test('localized literal calls in migrated screens are present in the catalog', () {
    final files = [
      'lib/src/features/hosts/presentation/host_list_screen.dart',
      'lib/src/features/settings/presentation/app_settings_screen.dart',
      'lib/src/features/settings/presentation/mobile_language_tile.dart',
      'lib/src/features/settings/presentation/mobile_editor_settings_tile.dart',
      'lib/src/features/settings/presentation/mobile_editor_theme_tile.dart',
      'lib/src/features/settings/presentation/mobile_editor_autosave_tile.dart',
      'lib/src/features/automations/presentation/automations_screen.dart',
      'lib/src/features/automations/presentation/mobile_automation_detail_widgets.dart',
      'lib/src/features/automations/presentation/mobile_automation_editor.dart',
      'lib/src/features/automations/presentation/mobile_automation_editor_helpers.dart',
      'lib/src/features/automations/presentation/mobile_automation_widgets.dart',
      'lib/src/features/workbench/presentation/workspace_hosted_reviews_screen.dart',
      'lib/src/features/workbench/presentation/mobile_hosted_review_comment_dialog.dart',
      'lib/src/features/workbench/presentation/mobile_hosted_review_task_body.dart',
      'lib/src/features/workbench/presentation/runtime_workspaces_screen.dart',
      'lib/src/features/workbench/presentation/workspace_row_widgets.dart',
      'lib/src/features/workbench/presentation/workspace_row_trays.dart',
      'lib/src/features/workbench/presentation/workspace_view_options_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_directory_browser_screen.dart',
      'lib/src/features/workbench/presentation/archived_workspaces_screen.dart',
      'lib/src/features/workbench/presentation/create_workspace_manual.dart',
      'lib/src/features/workbench/presentation/create_workspace_screen.dart',
      'lib/src/features/workbench/presentation/delete_workspace_dialog.dart',
      'lib/src/features/workbench/presentation/manual_sidebar_order_screen.dart',
      'lib/src/features/workbench/presentation/sleep_workspace_dialog.dart',
      'lib/src/features/workbench/presentation/workspace_tags_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_actions_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_trash_screen.dart',
      'lib/src/features/workbench/presentation/workspace_directory_picker_screen.dart',
      'lib/src/features/workbench/presentation/workspace_zip_create_screen.dart',
      'lib/src/features/workbench/presentation/workspace_zip_preview_screen.dart',
      'lib/src/features/workbench/presentation/workspace_media_preview_screen.dart',
      'lib/src/features/workbench/presentation/workspace_directory_batch.dart',
      'lib/src/features/workbench/presentation/workspace_directory_rename_batch.dart',
      'lib/src/features/workbench/presentation/workspace_directory_view_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_directory_places_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_content_search_screen.dart',
      'lib/src/features/workbench/presentation/workspace_search_history_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_search_result_browser.dart',
      'lib/src/features/workbench/presentation/workspace_file_viewer_screen.dart',
      'lib/src/features/workbench/presentation/workspace_text_editor_screen.dart',
      'lib/src/features/workbench/presentation/mobile_workspace_editor_find_bar.dart',
      'lib/src/features/workbench/presentation/workspace_file_diff_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_revision_patch_screen.dart',
      'lib/src/features/workbench/presentation/mobile_git_patch_view.dart',
      'lib/src/features/workbench/presentation/workspace_git_history_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_stash_manager_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_stash_preview_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_stash_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_status_screen.dart',
      'lib/src/features/terminal/presentation/terminal_accessory_bar.dart',
      'lib/src/features/terminal/presentation/terminal_compose_bar.dart',
      'lib/src/features/terminal/presentation/terminal_compose_history_screen.dart',
      'lib/src/features/terminal/presentation/terminal_draft_editor_screen.dart',
      'lib/src/features/terminal/presentation/terminal_output_search_screen.dart',
      'lib/src/features/terminal/presentation/terminal_shortcut_palette.dart',
      'lib/src/features/terminal/presentation/terminal_tab_state_widgets.dart',
      'lib/src/features/terminal/presentation/terminal_tab_view.dart',
      'lib/src/features/terminal/presentation/workspace_new_tab_sheet.dart',
      'lib/src/features/terminal/presentation/workspace_panel_search.dart',
      'lib/src/features/terminal/presentation/workspace_side_panel.dart',
      'lib/src/features/terminal/presentation/workspace_tab_navigator_screen.dart',
      'lib/src/features/terminal/presentation/workspace_tab_strip.dart',
      'lib/src/features/terminal/presentation/workspace_tabs_close.dart',
      'lib/src/features/terminal/presentation/workspace_tabs_screen.dart',
      'lib/src/features/workbench/presentation/mobile_agent_context_screen.dart',
      'lib/src/features/workbench/presentation/mobile_agent_dashboard_launch_dialog.dart',
      'lib/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart',
      'lib/src/features/workbench/presentation/mobile_agent_history_screen.dart',
      'lib/src/features/hosts/presentation/pair_host_screen.dart',
      'lib/src/features/hosts/presentation/pairing/pairing_confirm_card.dart',
      'lib/src/features/hosts/presentation/pairing/pairing_manual_entry_sheet.dart',
      'lib/src/features/hosts/presentation/pairing/pairing_scanner_view.dart',
      'lib/src/features/hosts/presentation/rename_host_dialog.dart',
      'lib/src/features/accounts/presentation/accounts_screen.dart',
      'lib/src/features/accounts/presentation/cloud_account_card.dart',
      'lib/src/features/accounts/presentation/cloud_server_dialog.dart',
      'lib/src/features/updater/presentation/mobile_update_prompt.dart',
      'lib/src/features/settings/presentation/host_settings_screen.dart',
      'lib/src/features/settings/presentation/host_general_parity_tiles.dart',
      'lib/src/features/settings/presentation/host_agent_tools_section.dart',
      'lib/src/features/runtime/presentation/host_dashboard_screen.dart',
      'lib/src/design_system/forms/alera_rename_dialog.dart',
      'lib/src/features/terminal/presentation/mobile_terminal_display_screen.dart',
      'lib/src/features/terminal/presentation/terminal_keys_settings_screen.dart',
      'lib/src/features/terminal/presentation/custom_key_dialog.dart',
      'lib/src/features/ai_dictation/presentation/mobile_ai_dictation_settings_screen.dart',
      'lib/src/features/ai_dictation/presentation/mobile_ai_dictation_provider_settings.dart',
      'lib/src/features/ai_dictation/presentation/mobile_ai_dictation_settings_controls.dart',
      'lib/src/features/ai_dictation/presentation/mobile_ai_dictation_settings_models.dart',
      'lib/src/features/ai_dictation/presentation/mobile_ai_dictation_control.dart',
      'lib/src/features/ai_dictation/presentation/mobile_ai_dictation_review_bar.dart',
      'lib/src/features/quotas/presentation/agent_quotas_screen.dart',
      'lib/src/features/quotas/presentation/quota_hosts_settings_screen.dart',
      'lib/src/features/quotas/presentation/quota_settings_screen.dart',
      'lib/src/features/quotas/presentation/claude_quota_profile_dialog.dart',
      'lib/src/features/quotas/presentation/quota_status_pill.dart',
      'lib/src/features/quotas/presentation/home_quotas_section.dart',
      'lib/src/features/configuration_sync/presentation/configuration_sync_screen.dart',
      'lib/src/features/diagnostics/presentation/diagnostics_screen.dart',
      'lib/src/design_system/configuration/alera_configuration_review.dart',
      'lib/src/features/workbench/presentation/workspace_git_sync_screen.dart',
      'lib/src/features/workbench/presentation/mobile_workspace_text_find_screen.dart',
      'lib/src/features/workbench/presentation/mobile_workspace_outline_sheet.dart',
      'lib/src/features/workbench/presentation/mobile_workspace_content_location_view.dart',
      'lib/src/features/workbench/presentation/workspace_host_image_preview_screen.dart',
      'lib/src/features/workbench/presentation/mobile_directory_breadcrumb.dart',
      'lib/src/features/workbench/presentation/mobile_markdown_document.dart',
      'lib/src/features/workbench/presentation/mobile_workspace_go_to_line_dialog.dart',
      'lib/src/features/workbench/presentation/mobile_create_folder_dialog.dart',
      'lib/src/features/workbench/presentation/workspace_file_picker_sheet.dart',
      'lib/src/features/workbench/presentation/desktop_file_navigation_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_checkout_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_refs_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_integration_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_archive_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_ai_review_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_commit_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_commit_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_file_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_recovery_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_integration_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_scope_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_branch_manager_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_history_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_remote_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_tag_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_remote_tag_screen.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_stash_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_compare_screen.dart',
      'lib/src/features/workbench/presentation/mobile_git_changed_file_status_filter.dart',
      'lib/src/features/workbench/presentation/workspace_file_upload_screen.dart',
      'lib/src/features/workbench/presentation/workspace_file_export_screen.dart',
      'lib/src/features/workbench/presentation/workspace_branch_switch.dart',
      'lib/src/features/workbench/presentation/workspace_nested_git_conflict_editor.dart',
      'lib/src/features/workbench/presentation/workspace_branch_picker.dart',
      'lib/src/features/workbench/presentation/workspace_batch_upload_screen.dart',
      'lib/src/features/workbench/presentation/mobile_language_navigation_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_file_details_sheet.dart',
      'lib/src/features/workbench/presentation/workspace_git_blame_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_file_latest_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_file_history_screen.dart',
      'lib/src/features/workbench/presentation/workspace_git_file_compare_screen.dart',
      'lib/src/features/workbench/presentation/mobile_agent_dashboard_batch_screen.dart',
      'lib/src/features/workbench/presentation/mobile_agent_history_recovery_screen.dart',
    ];
    final call = RegExp(
      r"MobileText\(\s*'((?:\\.|[^'\\])+)'|mobileText\(\s*context,\s*'((?:\\.|[^'\\])+)'",
    );
    for (final file in files) {
      for (final match in call.allMatches(File(file).readAsStringSync())) {
        final key = (match.group(1) ?? match.group(2)!)
            .replaceAll(r'\n', '\n')
            .replaceAll(r"\'", "'");
        expect(mobileStrings.containsKey(key), isTrue, reason: '$file: $key');
      }
    }
  });

  test('device language persists through repository recreation; invalid values follow system', () async {
    final prefs = SharedPreferencesAsync();
    final store = DeviceMobileLanguagePreferences(prefs);
    expect(await store.load(), MobileAppLanguage.system);
    for (final language in MobileAppLanguage.values) {
      await store.save(language);
      expect(await prefs.getString(mobileLanguagePreferenceKey), language.name);
      expect(
        await DeviceMobileLanguagePreferences(SharedPreferencesAsync()).load(),
        language,
      );
    }
    await prefs.setString(mobileLanguagePreferenceKey, 'unsupported-language');
    expect(await store.load(), MobileAppLanguage.system);
  });

  testWidgets(
    'real App settings change language in place and keep the same navigator',
    (tester) async {
      final dispatcher = tester.binding.platformDispatcher;
      dispatcher.localeTestValue = const Locale('en');
      addTearDown(dispatcher.clearLocaleTestValue);
      final repository = MemoryHostRepository();
      final cloud = MemoryCloudAccountRepository();
      Future<void> mount() async {
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              hostRepositoryProvider.overrideWithValue(repository),
              cloudAccountRepositoryProvider.overrideWithValue(cloud),
            ],
            child: const AleraMobileApp(),
          ),
        );
        await tester.pumpAndSettle();
      }

      await mount();
      expect(find.text('No paired hosts'), findsOneWidget);
      await tester.tap(find.byTooltip('Settings'));
      await tester.pumpAndSettle();
      expect(find.text('App Language'), findsOneWidget);
      final navigator = Navigator.of(
        tester.element(find.byType(MobileLanguageTile)),
      );
      await tester.tap(find.text('App Language'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('繁體中文'));
      await tester.pumpAndSettle();
      expect(find.text('介面語言'), findsOneWidget);
      expect(find.text('設定'), findsOneWidget);
      final tileContext = tester.element(find.byType(MobileLanguageTile));
      expect(Localizations.localeOf(tileContext), const Locale('zh', 'TW'));
      expect(Navigator.of(tileContext), same(navigator));
      expect(
        await SharedPreferencesAsync().getString(mobileLanguagePreferenceKey),
        'traditionalChinese',
      );
      await tester.tap(find.text('介面語言'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('日本語'));
      await tester.pumpAndSettle();
      expect(find.text('表示言語'), findsOneWidget);
      expect(
        Localizations.localeOf(tester.element(find.byType(MobileLanguageTile))),
        const Locale('ja', 'JP'),
      );
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      await mount();
      expect(find.text('ペアリング済みホストがありません'), findsOneWidget);
      await tester.tap(find.byTooltip('設定'));
      await tester.pumpAndSettle();
      expect(find.text('表示言語'), findsOneWidget);
      await tester.tap(find.text('表示言語'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('システムに従う'));
      await tester.pumpAndSettle();
      expect(find.text('App Language'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'language save failure keeps previous locale; shared management follows app locale',
    (tester) async {
      final store = _FailingStore();
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            mobileLanguagePreferencesProvider.overrideWithValue(store),
          ],
          child: Consumer(
            builder: (context, ref, _) {
              final language =
                  ref.watch(mobileLanguageControllerProvider).value ??
                  MobileAppLanguage.english;
              return MaterialApp(
                supportedLocales: mobileSupportedLocales,
                localizationsDelegates: GlobalMaterialLocalizations.delegates,
                locale: language.explicitLocale,
                home: const Scaffold(
                  body: Column(
                    children: [MobileLanguageTile(), ManagementText('Cancel')],
                  ),
                ),
              );
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('取消'), findsOneWidget);
      await tester.tap(find.text('介面語言'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('日本語'));
      await tester.pumpAndSettle();
      expect(find.text('介面語言'), findsOneWidget);
      expect(find.text('無法儲存語言設定，請再試一次。'), findsOneWidget);
      expect(store.attempts, 1);
    },
  );
}

final class _FailingStore implements MobileLanguagePreferences {
  int attempts = 0;
  @override
  Future<MobileAppLanguage> load() async =>
      MobileAppLanguage.traditionalChinese;
  @override
  Future<void> save(MobileAppLanguage language) async {
    attempts++;
    throw StateError('Fixture write failure');
  }
}
