import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

/// The data both desktop apps have to agree on.
List<Map<String, dynamic>> _fixture(String name) => (jsonDecode(
  File('../alera_management/test/fixtures/editor_assist/$name.json')
      .readAsStringSync(),
) as List).cast<Map<String, dynamic>>();

void main() {
  test('reads a change out of a reply', () {
    for (final one in _fixture('reply_parsing')) {
      final parsed = managementEditReply(one['reply'] as String);
      expect(parsed.editId, one['editId'], reason: '${one['name']}');
      expect(parsed.proposal, one['proposal'], reason: '${one['name']}');
      if (one['answer'] case final answer?) {
        expect(parsed.answer, answer, reason: '${one['name']}');
      }
    }
  });

  test('places a change only where it belongs', () {
    for (final one in _fixture('placement')) {
      final place = managementEditPlace(
        one['captured'] as String,
        one['start'] as int,
        one['end'] as int,
        one['current'] as String,
      );
      expect(
        place == null ? null : [place.$1, place.$2],
        one['place'],
        reason: '${one['name']}',
      );
    }
  });

  test('keeps the line breaks of the file', () {
    for (final one in _fixture('replacement')) {
      expect(
        managementEditInsertion(
          one['text'] as String,
          one['start'] as int,
          one['end'] as int,
          one['proposal'] as String,
        ),
        one['inserted'],
        reason: '${one['name']}',
      );
    }
  });

  test('keys unsaved text of the group chat by its one recipient', () {
    for (final one in _fixture('sent_once_keys')) {
      if (one['room'] != true) continue;
      expect(
        managementRoomSentKey(
          (one['recipients'] as List).cast<String>(),
          starts: one['startsWorker'] as bool,
        ),
        one['key'],
        reason: '${one['name']}',
      );
    }
  });

  test('tells the lines that go and come', () {
    for (final one in _fixture('lines')) {
      final text = one['text'] as String;
      final (start, end) = (one['start'] as int, one['end'] as int);
      final inserted = one['inserted'] as String;
      final lines = managementEditLines(text, start, end, inserted);
      expect(lines.line, one['line'], reason: '${one['name']}');
      expect(lines.removed, one['removed'], reason: '${one['name']}');
      expect(lines.added, one['added'], reason: '${one['name']}');
    }
  });
}
