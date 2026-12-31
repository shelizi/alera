import 'dart:async';

import 'package:alera/src/platform/runtime_host/runtime_host_transport_errors.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the group chat asks again after the desktop client timed out', (
    tester,
  ) async {
    var slow = false;
    final changes = StreamController<String?>.broadcast();
    addTearDown(changes.close);
    final client = ManagementAgentClient((type, _, _) async {
      if (slow) {
        throw TerminalHostRequestTimeoutException(
          type,
          const Duration(seconds: 10),
        );
      }
      return switch (type.split('.').last) {
        'bots' => {
          'revision': 1,
          'bots': <Object?>[],
          'schedules': <Object?>[],
        },
        'rooms' => {
          'rooms': [
            {'projectId': 'app', 'name': 'App'},
          ],
          'room': {'features': <Object?>[], 'workers': <Object?>[]},
        },
        'roomMessages' => {
          'messages': [
            {
              'sequence': 1,
              'id': 'm1',
              'projectId': 'app',
              'author': 'user',
              'authorName': '',
              'text': 'Hi',
              'createdAt': '2026-12-28T10:00:00Z',
            },
          ],
          'assignments': <Object?>[],
          'hasMore': false,
        },
        _ => throw StateError('Unexpected $type'),
      };
    });
    final rooms = ManagementRoomsController(client, changes.stream);
    // Also when it was slow from the start.
    slow = true;
    rooms.open('');
    await tester.pump();
    await tester.pump();
    expect(rooms.loaded, isFalse);
    expect(rooms.error, isNull);

    slow = false;
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    await tester.pump();
    expect(rooms.messages.single.text, 'Hi');

    slow = true;
    changes.add(null);
    await tester.pump();
    await tester.pump();
    expect(rooms.messages.single.text, 'Hi');
    expect(rooms.error, isNull);
    // A retry is waiting, and a tear down would be too late to end it.
    rooms.dispose();
  });
}
