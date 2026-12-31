import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final cases = (jsonDecode(
    File('../../test/fixtures/room_message_state/cases.json')
        .readAsStringSync(),
  ) as List<Object?>).cast<Map<String, Object?>>();

  ManagementRoomMessage read(Map<String, Object?> json) =>
      ManagementRoomMessage.fromJson(json)!;
  Map<String, Object?> told(ManagementRoomOutbound outbound) => {
    'state': outbound.state,
    'canTakeBack': outbound.canTakeBack,
    'canRetry': outbound.canRetry,
  };

  test('a message of an older Host is judged as the shared cases say', () {
    for (final each in cases) {
      final message = read(each['message']! as Map<String, Object?>);
      expect(message.hostOutbound, isNull);
      expect(told(message.outbound), each['expect'], reason: '${each['name']}');
    }
  });

  test('what the Host says is taken as it is', () {
    for (final each in cases) {
      final message = read({
        ...each['message']! as Map<String, Object?>,
        'outbound': each['expect'],
      });
      expect(told(message.outbound), each['expect'], reason: '${each['name']}');
    }
    final message = read({
      ...cases.first['message']! as Map<String, Object?>,
      'outbound': {'state': 'queued', 'canTakeBack': true, 'canRetry': true},
    });
    expect(message.outbound.canTakeBack, isTrue);
    expect(message.outbound.canRetry, isTrue);
  });
}
