import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/configuration_sync/presentation/lead_settings_review_view.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

const _review = LeadSettingsReview(
  stamp: 'stamp',
  headRevision: 3,
  revision: 3,
  deviceName: 'Laptop',
  items: [
    LeadSettingsDifference(
      id: 'purpose',
      local: 'token=abc\nshort',
      shared: 'long',
      change: LeadSettingsChange.both,
      suggested: LeadSettingsSide.local,
      confirm: true,
    ),
    LeadSettingsDifference(
      id: 'agent',
      local: null,
      shared: null,
      change: LeadSettingsChange.elsewhere,
      suggested: LeadSettingsSide.shared,
      localAgent: LeadSettingsAgent(provider: 'claude'),
      sharedAgent: LeadSettingsAgent(
        provider: 'codex',
        model: 'GPT',
        readiness: LeadAgentReadiness.agentMissing,
      ),
    ),
    LeadSettingsDifference(
      id: 'wakesADay',
      local: 200,
      shared: 50,
      change: LeadSettingsChange.elsewhere,
      suggested: LeadSettingsSide.shared,
    ),
  ],
  purpose: LeadPurposeReview(
    text: 'token=abc\nshort',
    sharedBefore: false,
    suggestsUpload: false,
    findings: [
      LeadTextFinding(
        kind: LeadTextFindingKind.secret,
        line: 1,
        excerpt: 'token=…',
      ),
    ],
  ),
  agentInUse: LeadSettingsAgent(provider: 'claude'),
);

void main() {
  Future<List<Object>> show(
    WidgetTester tester,
    LeadSettingsSyncState state, {
    Locale locale = const Locale('en'),
  }) async {
    final calls = <Object>[];
    await tester.pumpWidget(
      MaterialApp(
        locale: locale,
        supportedLocales: supportedAleraLocales,
        localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
          AleraLocalizationsDelegate(),
          ...GlobalMaterialLocalizations.delegates,
        ],
        theme: .dark(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: LeadSettingsReviewView(
              state: state,
              onRefresh: () {},
              onHistory: () {},
              onRestore: calls.add,
              onRetry: () {},
              onChoice: (id, side) => calls.add((id, side)),
              onConfirm: (id, on) => calls.add((id, on)),
              onEditPurpose: calls.add,
              onCheckPurpose: () => calls.add('check'),
              onSharePurpose: calls.add,
              onApply: calls.add,
            ),
          ),
        ),
      ),
    );
    return calls;
  }

  FilledButton upload(WidgetTester tester) =>
      tester.widget(find.byKey(const Key('lead-settings-upload')));

  testWidgets('shows both sides, the whole text and what is wrong with it', (
    tester,
  ) async {
    final calls = await show(
      tester,
      LeadSettingsSyncState.of(_review),
      locale: const Locale('zh', 'TW'),
    );
    for (final text in [
      '你的伺服器和它的備份讀得到這些文字。',
      '第 1 行可能含有金鑰或密碼：token=…',
      '每台電腦各自計算，兩台一起用就是兩倍。',
      '版本 3，來自 Laptop',
    ]) {
      expect(find.text(text), findsOneWidget, reason: text);
    }
    expect(find.textContaining('這台沒有安裝 Codex'), findsOneWidget);
    expect(find.text('token=abc\nshort'), findsNWidgets(2));
    expect(upload(tester).onPressed, isNotNull);
    await tester.tap(find.byKey(const Key('lead-settings-purpose-shared')));
    expect(calls, [('purpose', LeadSettingsSide.shared)]);
  });

  testWidgets('other instructions are taken only after a confirmation', (
    tester,
  ) async {
    final state = LeadSettingsSyncState.of(_review).copyWith(
      choices: {
        'purpose': LeadSettingsSide.shared,
        'agent': LeadSettingsSide.local,
        'wakesADay': LeadSettingsSide.local,
      },
    );
    final calls = await show(tester, state);
    expect(find.byKey(const Key('lead-text')), findsNothing);
    expect(upload(tester).onPressed, isNull);
    await tester.tap(find.byKey(const Key('lead-settings-confirm-purpose')));
    expect(calls, [('purpose', true)]);
    await show(tester, state.copyWith(confirmed: {'purpose'}));
    expect(upload(tester).onPressed, isNotNull);
  });

  testWidgets('a changed text waits for its check', (tester) async {
    final calls = await show(
      tester,
      LeadSettingsSyncState.of(_review).copyWith(draft: 'other'),
    );
    expect(upload(tester).onPressed, isNull);
    await tester.ensureVisible(find.byKey(const Key('lead-text-check')));
    await tester.tap(find.byKey(const Key('lead-text-check')));
    expect(calls, ['check']);
  });

  testWidgets('a server that is too old is named', (tester) async {
    await show(
      tester,
      LeadSettingsSyncState.of(const LeadSettingsReview(supported: false)),
      locale: const Locale('zh', 'TW'),
    );
    expect(find.textContaining('你的伺服器版本太舊'), findsOneWidget);
    expect(find.textContaining('其他設定照常同步'), findsOneWidget);
    expect(find.byKey(const Key('lead-settings-upload')), findsNothing);
  });
}
