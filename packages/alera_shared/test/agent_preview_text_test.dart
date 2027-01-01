import 'dart:convert';
import 'dart:io';

import 'package:alera_shared/agent_preview_text.dart';
import 'package:test/test.dart';

void main() {
  test('the shared cases read as in the GPUI app', () {
    final cases = jsonDecode(
      File('test/agent_preview_text_cases.json').readAsStringSync(),
    ) as List;
    expect(cases.length, greaterThan(10));
    for (final entry in cases.cast<Map<String, Object?>>()) {
      expect(
        agentPreviewText(entry['source']! as String),
        entry['preview'],
        reason: '${entry['name']}',
      );
    }
  });
}
