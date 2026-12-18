import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/features/automations/application/mobile_automation_providers.dart';
import 'package:alera_mobile/src/features/automations/presentation/automations_screen.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/automations/domain/mobile_automation.dart';
import 'package:alera_mobile/src/features/automations/infra/mobile_runtime_automation_repository.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_detail_widgets.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_editor.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_widgets.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

void main() {
  testWidgets(
    'automation detail follows the app locale without editing prompt data',
    (tester) async {
      final locale = ValueNotifier(const Locale('en'));
      addTearDown(locale.dispose);
      final client = _NoRequestsClient();
      const automation = MobileAutomation(
        id: 'automation-1',
        name: 'User Automation {Cancel}',
        slug: 'user-automation',
        state: 'draft',
        revision: 1,
        approvedRevision: null,
        schedule: {},
        target: {},
        promptTemplate: 'Send {{custom.variable}}',
      );
      const detail = MobileAutomationDetail(
        automation: automation,
        runs: [],
        audit: [],
        occurrences: [],
        effectivePolicies: {},
      );
      var changes = 0;
      final sheet = MobileAutomationDetailSheet(
        detail: detail,
        repository: MobileRuntimeAutomationRepository(client),
        client: client,
        onChanged: () => changes++,
      );
      await tester.pumpWidget(_localizedApp(locale, sheet));

      for (final (language, title, warning) in [
        (
          const Locale('en'),
          'Prompt Preview',
          'Unknown prompt variable: custom.variable',
        ),
        (const Locale('zh', 'TW'), '提示詞預覽', '未知的提示詞變數：custom.variable'),
        (const Locale('zh', 'CN'), '提示词预览', '未知的提示词变量：custom.variable'),
        (
          const Locale('ja', 'JP'),
          'プロンプトのプレビュー',
          '不明なプロンプト変数: custom.variable',
        ),
      ]) {
        locale.value = language;
        await tester.pumpAndSettle();
        expect(find.text(title), findsOneWidget);
        expect(find.text(warning, findRichText: true), findsOneWidget);
        expect(find.text('User Automation {Cancel}'), findsOneWidget);
        expect(find.text('Send {{custom.variable}}'), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
      expect(changes, 0);
    },
  );

  testWidgets(
    'an open policy dialog preserves its unsaved switch on locale change',
    (tester) async {
      final locale = ValueNotifier(const Locale('en'));
      addTearDown(locale.dispose);
      var changed = false;
      bool? approved;
      await tester.pumpWidget(
        _localizedApp(
          locale,
          Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                final result =
                    await showDialog<
                      ({
                        bool activate,
                        bool execute,
                        bool restrictive,
                        bool local,
                      })
                    >(
                      context: context,
                      builder: (_) =>
                          const MobilePolicyDialog(profile: {}, project: {}),
                    );
                changed = true;
                approved = result?.execute;
              },
              child: const Text('open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('May Execute'));
      await tester.pumpAndSettle();

      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('適用中の自動化ポリシー'), findsOneWidget);
      final toggle = find.ancestor(
        of: find.text('実行を許可'),
        matching: find.byType(SwitchListTile),
      );
      expect(tester.widget<SwitchListTile>(toggle).value, isTrue);
      expect(changed, isFalse);
      await tester.tap(find.text('ポリシーを保存'));
      await tester.pumpAndSettle();
      expect(changed, isTrue);
      expect(approved, isTrue);
    },
  );

  testWidgets('Run Now preserves overlap and approval across all locales', (
    tester,
  ) async {
    final locale = ValueNotifier(const Locale('en'));
    addTearDown(locale.dispose);
    (bool, String, bool, bool)? result;
    var returns = 0;
    await tester.pumpWidget(
      _localizedApp(
        locale,
        Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              result = await showDialog<(bool, String, bool, bool)>(
                context: context,
                builder: (_) => const MobileRunChoiceDialog(),
              );
              returns++;
            },
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Run Precheck'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Approve Exact Revision'));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(DropdownButtonFormField<String>));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Run Latest Once').last);
    await tester.pumpAndSettle();

    for (final (language, title, selection) in [
      (const Locale('en'), 'Run Now', 'Run Latest Once'),
      (const Locale('zh', 'TW'), '立即執行', '只執行最新的一次'),
      (const Locale('zh', 'CN'), '立即运行', '只运行最新的一次'),
      (const Locale('ja', 'JP'), '今すぐ実行', '最新の実行のみ 1 回実行'),
    ]) {
      locale.value = language;
      await tester.pumpAndSettle();
      expect(find.text(title), findsOneWidget);
      expect(find.text(selection), findsOneWidget);
      expect(returns, 0);
      expect(tester.takeException(), isNull);
    }
    await tester.tap(find.widgetWithText(FilledButton, '実行'));
    await tester.pumpAndSettle();
    expect(returns, 1);
    expect(result, (false, 'runLatestOnce', false, true));
  });

  testWidgets('pause dialog translates without changing its wire choices', (
    tester,
  ) async {
    final locale = ValueNotifier(const Locale('en'));
    addTearDown(locale.dispose);
    final choices = <String?>[];
    await tester.pumpWidget(
      _localizedApp(
        locale,
        Builder(
          builder: (context) => TextButton(
            onPressed: () async => choices.add(
              await showDialog<String>(
                context: context,
                builder: (_) => const MobilePauseChoiceDialog(),
              ),
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    locale.value = const Locale('zh', 'TW');
    await tester.pumpAndSettle();
    expect(find.text('暫停自動化'), findsOneWidget);
    expect(choices, isEmpty);
    await tester.tap(find.text('讓執行中的作業繼續'));
    await tester.pumpAndSettle();
    expect(choices, ['continue-active']);

    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    locale.value = const Locale('ja', 'JP');
    await tester.pumpAndSettle();
    expect(choices, hasLength(1));
    await tester.tap(find.text('実行中の処理をキャンセル'));
    await tester.pumpAndSettle();
    expect(choices, ['continue-active', 'cancel-active']);
  });

  testWidgets('catalog keeps typed filters and import JSON on locale changes', (
    tester,
  ) async {
    final locale = ValueNotifier(const Locale('en'));
    addTearDown(locale.dispose);
    final host = PairedHostProfile(
      id: 'host',
      displayName: 'Host',
      endpoint: 'ws://localhost',
      runtimeId: 'runtime',
      deviceId: 'device',
      pairedAt: DateTime.utc(2026),
    );
    var loads = 0;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          mobileAutomationCatalogProvider('host', false).overrideWith((ref) {
            loads++;
            return const <MobileAutomation>[];
          }),
        ],
        child: _localizedApp(locale, AutomationsScreen(host: host)),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('No automations are configured on this host.'),
      findsOneWidget,
    );
    await tester.enterText(find.byType(TextField).first, 'Cancel {state}');
    await tester.tap(find.byTooltip('Import'));
    await tester.pumpAndSettle();
    final jsonField = find.descendant(
      of: find.byType(AlertDialog),
      matching: find.byType(TextField),
    );
    await tester.enterText(jsonField, '[1, 2]');
    locale.value = const Locale('ja', 'JP');
    await tester.pumpAndSettle();
    expect(find.text('自動化をインポート'), findsOneWidget);
    expect(find.text('[1, 2]'), findsOneWidget);
    expect(loads, 1);
    await tester.tap(find.widgetWithText(FilledButton, 'インポート'));
    await tester.pumpAndSettle();
    expect(find.text('カタログの JSON はオブジェクトである必要があります。'), findsOneWidget);
    expect(find.text('Cancel {state}'), findsOneWidget);
    expect(loads, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('editor changes language without rewriting an automation draft', (
    tester,
  ) async {
    const workspaceId = 'workspace-{id}';
    const profileId = 'profile-Cancel';
    const runAt = '2027-01-02T01:00:00Z';
    const badPrompt = 'draft {{unrecognized.key}}';
    const validPrompt = 'draft {{run.id}}';
    const automation = MobileAutomation(
      id: 'automation-abc',
      name: 'User {state}',
      slug: 'user-automation',
      state: 'paused',
      revision: 7,
      approvedRevision: 6,
      schedule: {
        'oneTime': {'at': runAt, 'timezone': 'Asia/Taipei'},
      },
      target: {
        'freshTab': {'workspaceId': workspaceId, 'agentProfileId': profileId},
      },
      raw: {'overlapPolicy': 'runLatestOnce'},
    );
    final locale = ValueNotifier(const Locale('en'));
    addTearDown(locale.dispose);
    Map<String, Object?>? result;
    var returns = 0;
    await tester.pumpWidget(
      _localizedApp(
        locale,
        Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              result = await showMobileAutomationEditor(
                context,
                initial: automation,
              );
              returns++;
            },
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    Finder field(String label) => find.byWidgetPredicate(
      (widget) => widget is TextField && widget.decoration?.labelText == label,
    );
    final prompt = field('Prompt Template');
    await tester.ensureVisible(prompt);
    await tester.enterText(prompt, badPrompt);

    final save = find.widgetWithText(FilledButton, 'Save Automation');
    await tester.ensureVisible(save);
    await tester.tap(save);
    await tester.pumpAndSettle();

    for (final (language, title, promptLabel, schedule, workspace, warning) in [
      (
        const Locale('en'),
        'Edit Automation',
        'Prompt Template',
        'One Time',
        'workspace-{id} (Current)',
        'Unknown prompt variable: {{unrecognized.key}}',
      ),
      (
        const Locale('zh', 'TW'),
        '編輯自動化',
        '提示詞範本',
        '單次',
        'workspace-{id}（目前）',
        '未知的提示詞變數：{{unrecognized.key}}',
      ),
      (
        const Locale('zh', 'CN'),
        '编辑自动化',
        '提示词模板',
        '单次',
        'workspace-{id}（当前）',
        '未知的提示词变量：{{unrecognized.key}}',
      ),
      (
        const Locale('ja', 'JP'),
        '自動化を編集',
        'プロンプトテンプレート',
        '一度のみ',
        'workspace-{id}（現在）',
        '不明なプロンプト変数: {{unrecognized.key}}',
      ),
    ]) {
      locale.value = language;
      await tester.pumpAndSettle();
      expect(find.text(title), findsOneWidget);
      expect(find.text(schedule), findsOneWidget);
      expect(find.text(workspace), findsOneWidget);
      expect(find.text(warning), findsOneWidget);
      expect(
        tester.widget<TextField>(field(promptLabel)).controller!.text,
        badPrompt,
      );
      expect(returns, 0);
      expect(tester.takeException(), isNull);
    }
    final localizedPrompt = field('プロンプトテンプレート');
    await tester.ensureVisible(localizedPrompt);
    await tester.enterText(localizedPrompt, validPrompt);
    final localizedSave = find.widgetWithText(FilledButton, '自動化を保存');
    await tester.ensureVisible(localizedSave);
    await tester.tap(localizedSave);
    await tester.pumpAndSettle();
    expect(returns, 1);
    expect(result?['id'], automation.id);
    expect(result?['name'], automation.name);
    expect(result?['schedule'], automation.schedule);
    expect(result?['target'], automation.target);
    expect(result?['state'], 'paused');
    expect(result?['overlapPolicy'], 'runLatestOnce');
    expect(result?['promptTemplate'], validPrompt);
  });
}

Widget _localizedApp(ValueNotifier<Locale> locale, Widget body) =>
    ValueListenableBuilder<Locale>(
      valueListenable: locale,
      builder: (_, value, _) => MaterialApp(
        locale: value,
        supportedLocales: mobileSupportedLocales,
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        home: Scaffold(body: body),
      ),
    );

class _NoRequestsClient implements MobileRuntimeClient {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
