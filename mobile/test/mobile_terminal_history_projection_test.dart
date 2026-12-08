import 'dart:convert';

import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_history_projection.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

void main() {
  test('newest page and preceding pages reproduce parsed history', () async {
    final text = List.generate(
      1700,
      (i) => '\x1b[31mrow $i 中文e\u0301\x1b[0m\r\n',
    ).join();
    final reference =
        Terminal(maxLines: 40000, preserveOrphanCombiningMarks: true)
          ..resize(80, 24)
          ..write(text);
    addTearDown(reference.dispose);
    final reader = await MobileTerminalHistoryProjection.open(
      snapshot: utf8.encode(text),
      cols: 80,
      rows: 24,
    );
    addTearDown(reader.close);
    var page = reader.initialPage;
    expect(page.end, reference.buffer.height);
    expect(page.rows.length, 300);
    expect(page.hasEarlier, isTrue);
    var count = 0;
    while (true) {
      expect(page.rows.length, page.end - page.start);
      for (final row in page.rows) {
        final expected = reference.buffer.lines[row.index];
        expect(row.length, expected.length);
        expect(row.wrapped, expected.isWrapped);
        expect(row.cells, orderedEquals(expected.data));
        for (var c = 0; c < expected.length; c++) {
          expect(row.combining[c], expected.getCombiningCharacters(c));
          expect(row.underlineColors[c] ?? 0, expected.getUnderlineColor(c));
        }
      }
      count += page.rows.length;
      if (!page.hasEarlier) break;
      final boundary = page.start;
      page = await reader.previous(before: boundary);
      expect(page.end, boundary);
    }
    expect(count, reference.buffer.height);
    expect((await reader.previous(before: 0)).rows, isEmpty);
    expect(() => reader.previous(before: -1), throwsRangeError);
    reader.close();
    await expectLater(reader.previous(before: 0), throwsStateError);
  });

  test('alternate screen stays separate from main history', () async {
    final reader = await MobileTerminalHistoryProjection.open(
      snapshot: utf8.encode('main\r\n\x1b[?1049h\x1b[H\x1b[32mTUI'),
      cols: 80,
      rows: 24,
    );
    addTearDown(reader.close);
    final page = reader.initialPage;
    expect(page.alternateScreen, isTrue);
    expect(page.totalRows, 24);
    expect(page.hasEarlier, isFalse);
    expect(page.cursorX, 3);
  });

  test('invalid geometry fails before creating an isolate', () async {
    await expectLater(
      MobileTerminalHistoryProjection.open(
        snapshot: const [],
        cols: 0,
        rows: 24,
      ),
      throwsArgumentError,
    );
  });
}
