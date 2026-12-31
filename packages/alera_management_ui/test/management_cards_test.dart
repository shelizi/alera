import 'dart:convert';
import 'dart:io';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_card_view.dart';
import 'package:alera_management_ui/src/management_cards.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _show(WidgetTester tester, String source) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(child: ManagementMarkdown(source: source)),
      ),
    ),
  );
}

String _block(String json) => '```alera-card\n$json\n```';

void main() {
  test('the shared cases are read as the Rust side reads them', () {
    final cases = jsonDecode(
      File('../../rust/alera-core/src/chat_card/cases.json').readAsStringSync(),
    ) as List;
    expect(cases.length, greaterThan(25));
    for (final entry in cases.cast<Map<String, Object?>>()) {
      final name = entry['name'];
      final read = readManagementCard(entry['source']! as String);
      final outcome = switch (read) {
        ManagementCard() => 'card',
        ManagementCardFallback() => 'fallback',
        null => 'code',
      };
      expect(outcome, entry['outcome'], reason: '$name');
      if (read is ManagementCardFallback) {
        expect(read.title, entry['title'], reason: '$name');
        expect(read.text, entry['text'], reason: '$name');
      }
    }
  });

  testWidgets('each type is drawn and says that the Agent wrote it', (
    tester,
  ) async {
    for (final (json, shown) in [
      (
        '{"text":"s","v":1,"type":"table","columns":["branch"],"rows":[["main"]]}',
        'main',
      ),
      (
        '{"text":"s","v":1,"type":"progress","items":[{"label":"Build","value":60,"state":"ok"}]}',
        '60%',
      ),
      (
        '{"text":"s","v":1,"type":"compare","options":["A"],"rows":[{"label":"Size","values":["2 MB"],"best":0}]}',
        '2 MB',
      ),
      (
        '{"text":"s","v":1,"type":"stats","items":[{"label":"Passed","value":"718","note":"+6"}]}',
        '718',
      ),
      (
        '{"text":"s","v":1,"type":"steps","items":[{"label":"Code","detail":"now"}]}',
        'now',
      ),
    ]) {
      await _show(tester, _block(json));
      expect(find.text(shown), findsOneWidget);
      expect(find.text('From the Agent'), findsOneWidget);
      expect(find.byType(ButtonStyleButton), findsNothing);
      expect(find.byType(IconButton), findsNothing);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('a card that cannot be drawn shows its words and source', (
    tester,
  ) async {
    await _show(
      tester,
      _block('{"text":"The words","v":2,"type":"table","title":"Next"}'),
    );
    expect(find.text('The words'), findsOneWidget);
    expect(find.text('Next'), findsOneWidget);
    expect(find.textContaining('"v":2'), findsNothing);
    await tester.tap(find.text('Show Source'));
    await tester.pump();
    expect(find.textContaining('"v":2'), findsOneWidget);
  });

  testWidgets('broken and unfinished blocks stay code', (tester) async {
    for (final source in [
      _block('{"text":'),
      '```alera-card\n{"text":"s","v":1,"type":"table","columns":["a"],"rows":[]}',
    ]) {
      await _show(tester, source);
      expect(find.byType(ManagementCardView), findsNothing);
      expect(find.textContaining('"text"', findRichText: true), findsOneWidget);
    }
  });

  testWidgets('one message shows eight cards', (tester) async {
    final card = _block(
      '{"text":"s","v":1,"type":"table","columns":["a"],"rows":[]}',
    );
    await _show(tester, List.filled(10, card).join('\n\n'));
    expect(find.byType(ManagementCardView), findsNWidgets(8));
  });
}
