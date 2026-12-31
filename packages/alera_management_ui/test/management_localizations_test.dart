import 'dart:convert';
import 'dart:io';

import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:alera_management_ui/src/management_strings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('shared catalog matches generated Dart translations and preserves placeholders', () {
    final canonical = <String, dynamic>{};
    for (final file in Directory(
      'l10n/management_strings',
    ).listSync().whereType<File>()) {
      final entries =
          jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
      for (final entry in entries.entries) {
        expect(canonical, isNot(contains(entry.key)), reason: file.path);
        canonical[entry.key] = entry.value;
      }
    }
    expect(managementStrings, canonical);
    final placeholder = RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}');
    List<String> names(String text) =>
        placeholder.allMatches(text).map((m) => m.group(1)!).toList()..sort();
    for (final entry in managementStrings.entries) {
      expect(entry.value.length, 3, reason: entry.key);
      for (final translation in entry.value) {
        expect(translation.trim(), isNotEmpty, reason: entry.key);
        expect(names(translation), names(entry.key), reason: entry.key);
      }
    }
  });
  test(
    'pairing and disconnect sentences from another computer are translated',
    () {
      const sentences = [
        'The other computer is being asked by another one.',
        'Too many requests. Try again in ten minutes.',
        'Computer not paired.',
        'Computer no longer paired.',
        'Computer not approved.',
      ];
      for (final sentence in sentences) {
        expect(managementStrings[sentence], hasLength(3), reason: sentence);
      }
    },
  );
  test('locale mapping and one-pass interpolation preserve runtime values', () {
    expect(
      managementLocaleIndex(
        const Locale.fromSubtags(
          languageCode: 'zh',
          scriptCode: 'Hans',
          countryCode: 'TW',
        ),
      ),
      1,
    );
    expect(
      managementLocaleIndex(
        const Locale.fromSubtags(
          languageCode: 'zh',
          scriptCode: 'Hant',
          countryCode: 'CN',
        ),
      ),
      0,
    );
    expect(managementLocaleIndex(const Locale('zh')), 0);
    expect(managementLocaleIndex(const Locale('zh', 'SG')), 1);
    expect(managementLocaleIndex(const Locale('ja')), 2);
    expect(managementLocaleIndex(const Locale('fr')), isNull);
    expect(managementTranslate(const Locale('fr'), 'Send'), 'Send');
    expect(
      managementTranslate(const Locale('zh', 'TW'), 'Tool type: {kind}', {
        'kind': '{count}',
      }),
      '工具類型：{count}',
    );
    expect(
      managementTranslate(const Locale('ja'), '{count} of {total} sessions', {
        'count': 3,
        'total': 8,
      }),
      '8 件中 3 件',
    );
  });
  test('todo detail actions have Traditional Chinese translations', () {
    const locale = Locale('zh', 'TW');
    expect(managementTranslate(locale, 'Details'), '詳細資料');
    expect(
      managementTranslate(locale, 'Show details for {title}', {
        'title': '檢查建置',
      }),
      '查看「檢查建置」的細節',
    );
    expect(
      managementTranslate(locale, 'Hide details for {title}', {
        'title': '檢查建置',
      }),
      '收合「檢查建置」的細節',
    );
  });
  testWidgets(
    'mobile system locale changes update label without replacing child state',
    (tester) async {
      final dispatcher = tester.binding.platformDispatcher;
      dispatcher.localeTestValue = const Locale('zh', 'TW');
      addTearDown(dispatcher.clearLocaleTestValue);
      await tester.pumpWidget(
        const MaterialApp(
          home: ManagementSystemLocale(child: ManagementText('Send')),
        ),
      );
      expect(find.text('送出'), findsOneWidget);
      dispatcher.localeTestValue = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('送信'), findsOneWidget);
    },
  );
}
