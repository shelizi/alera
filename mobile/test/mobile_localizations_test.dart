import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_conflict_editor.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_view_sheet.dart';

import 'dart:convert';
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
  test('agent timeline and history search texts are translated', () {
    final texts = [
      for (final kind in ['goal', 'instruction', 'report', 'later kind'])
        MobileAgentContextMilestone(kind: kind, text: '', at: '').label,
      for (final part in ['Title', 'Goal', 'Progress', 'Milestone', 'History'])
        part,
      'Matched: {field}',
      'Could not search the connected Host. Reconnect or try again.',
      'Could not verify the selected native session or authorization.',
    ];
    for (final text in texts) {
      expect(mobileStrings[text], hasLength(3), reason: text);
    }
  });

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
    final canonical = <String, dynamic>{};
    for (final file in Directory(
      'l10n/mobile_strings',
    ).listSync().whereType<File>()) {
      final entries =
          jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
      for (final entry in entries.entries) {
        expect(canonical, isNot(contains(entry.key)), reason: file.path);
        canonical[entry.key] = entry.value;
      }
    }
    expect(mobileStrings, canonical);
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

  test(
    'localized literal calls throughout the app are present in the catalog',
    () {
      final files =
          Directory('lib')
              .listSync(recursive: true, followLinks: false)
              .whereType<File>()
              .where((file) => file.path.endsWith('.dart'))
              .toList()
            ..sort((a, b) => a.path.compareTo(b.path));
      expect(files, isNotEmpty);
      final call = RegExp(
        r"MobileText\(\s*'((?:\\.|[^'\\])+)'|mobileText\(\s*context,\s*'((?:\\.|[^'\\])+)'",
      );
      for (final file in files) {
        for (final match in call.allMatches(file.readAsStringSync())) {
          final key = (match.group(1) ?? match.group(2)!)
              .replaceAll(r'\n', '\n')
              .replaceAll(r"\'", "'");
          expect(
            mobileStrings.containsKey(key),
            isTrue,
            reason: '${file.path}: $key',
          );
        }
      }
    },
  );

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
