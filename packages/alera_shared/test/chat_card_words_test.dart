import 'dart:convert';
import 'dart:io';

import 'package:alera_shared/chat_card_words.dart';
import 'package:test/test.dart';

void main() {
  test('the shared cases say what the Host says', () {
    final cases = jsonDecode(
      File('../../rust/alera-core/src/chat_card/words.json').readAsStringSync(),
    ) as List;
    expect(cases.length, greaterThan(10));
    for (final entry in cases.cast<Map<String, Object?>>()) {
      expect(
        chatCardWords(entry['source']! as String),
        entry['words'],
        reason: '${entry['name']}',
      );
    }
  });
}
