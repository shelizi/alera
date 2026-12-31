import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// The lead writes an answer.
class _Writing extends Rooms {
  _Writing({bool offered = true}) {
    extra = {
      'features': [if (offered) 'stopAnswer'],
    };
    leadSettings = {
      'id': bot,
      'name': 'Scout',
      'provider': 'claude',
      'archived': false,
      'phase': 'running',
      'chatId': 'lead-chat',
    };
    host.answers['stopRoomAnswer'] = (request) {
      stopped.add(request);
      if (refuse) throw StateError('gone');
      if (writes) {
        leadSettings = {...leadSettings!, 'phase': 'ready'};
        changes.add(null);
      }
      return {'stopped': writes};
    };
  }
  final stopped = <ManagementJson>[];
  bool writes = true;
}

final _send = find.byKey(const Key('management-room-send'));

Future<void> _open(WidgetTester tester, _Writing rooms) async {
  await tester.pumpWidget(rooms.panel());
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
}

void main() {
  testWidgets('the send button stops the lead while nothing is written', (
    tester,
  ) async {
    final rooms = _Writing();
    await _open(tester, rooms);
    final icon = find.descendant(of: _send, matching: find.byIcon(Icons.stop));
    expect(icon, findsOneWidget);
    await tester.enterText(input, 'And the docs');
    await settle(tester);
    expect(icon, findsNothing);
    await tester.tap(_send);
    await settle(tester);
    expect(rooms.posted.single['text'], 'And the docs');
    expect(rooms.stopped, isEmpty);
    await tester.tap(_send);
    await settle(tester);
    expect(rooms.stopped, [
      {'botId': bot},
    ]);
    expect(icon, findsNothing);
    await close(tester);
  });

  testWidgets('its row and Escape stop it too, and a refusal is said', (
    tester,
  ) async {
    final rooms = _Writing()..writes = false;
    await _open(tester, rooms);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(find.text('Stop'));
    await settle(tester);
    expect(rooms.stopped, hasLength(1));
    expect(find.textContaining('Nothing was stopped'), findsOneWidget);
    rooms.refuse = true;
    await tester.tap(input);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(rooms.stopped, hasLength(2));
    expect(find.textContaining('could not be stopped'), findsOneWidget);
    await close(tester);
  });

  testWidgets('an older Host shows no stop button', (tester) async {
    await _open(tester, _Writing(offered: false));
    expect(find.byIcon(Icons.stop), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(find.text('Stop'), findsNothing);
    await close(tester);
  });
}
