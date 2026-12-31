import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final cases = (jsonDecode(
    File('../../test/fixtures/room_message_state/questions.json')
        .readAsStringSync(),
  ) as List<Object?>).cast<Map<String, Object?>>();

  Map<String, Object?> told(ManagementRoomQuestions asked) => {
    'state': asked.state.name,
    'confirmation': asked.isConfirmation,
  };

  test('a question of an older Host is judged as the shared cases say', () {
    for (final each in cases) {
      final asked = ManagementRoomQuestions.fromJson(each['question'])!;
      expect(asked.hostState, isNull);
      expect(told(asked), each['expect'], reason: '${each['name']}');
    }
  });

  test('what the Host says is taken as it is', () {
    final asked = ManagementRoomQuestions.fromJson({
      ...cases.first['question']! as Map<String, Object?>,
      'state': 'notNeeded',
      'confirmation': true,
    })!;
    expect(told(asked), {'state': 'notNeeded', 'confirmation': true});
  });
}
