import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/features/automations/domain/mobile_automation.dart';
import 'package:alera_mobile/src/features/automations/infra/mobile_runtime_automation_repository.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_detail_widgets.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_widgets.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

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
