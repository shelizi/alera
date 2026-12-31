import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// A Host whose answers to a sent message wait for the test.
class _SlowHost {
  final rooms = Rooms();
  final waiting = <Completer<void>>[];
  final changes = StreamController<String?>.broadcast();
  bool away = false;
  late final controller = ManagementRoomsController(
    ManagementAgentClient((method, payload, _) async {
      if (away) throw StateError('no Host');
      final name = method.split('.').last;
      if (name == 'postRoomMessage') {
        final answer = Completer<void>();
        waiting.add(answer);
        await answer.future;
      }
      return rooms.host.answers[name]!(payload);
    }),
    changes.stream,
  )..open('');

  List<(String, ManagementRoomDelivery?)> get shown => [
    for (final message in controller.messages) (message.text, message.delivery),
  ];
}

void main() {
  const sending = ManagementRoomDelivery.sending;
  const failed = ManagementRoomDelivery.failed;

  test('messages show at once and arrive once and in order', () async {
    final host = _SlowHost();
    await pumpEventQueue();
    for (final text in ['one', 'two', 'one']) {
      expect(host.controller.post(text, project: 'app'), isTrue);
    }
    expect(host.shown, [('one', sending), ('two', sending), ('one', sending)]);
    await pumpEventQueue();
    // The next one leaves when the Host has the one before it.
    expect(host.waiting, hasLength(1));

    // Another app writes in between. No change is announced at all.
    host.rooms.say('from the phone');
    host.waiting[0].complete();
    await pumpEventQueue();
    expect(host.waiting, hasLength(2));
    expect(host.shown, [
      ('from the phone', null),
      ('one', null),
      ('two', sending),
      ('one', sending),
    ]);

    host.waiting[1].completeError(StateError('gone'));
    await pumpEventQueue();
    host.waiting[2].complete();
    await pumpEventQueue();
    expect(host.shown.last, ('two', failed));
    final unsent = host.controller.messages.last;
    expect(host.controller.isOutgoing(unsent), isTrue);

    unawaited(host.controller.retry(unsent));
    unawaited(host.controller.retry(unsent));
    await pumpEventQueue();
    expect(host.waiting, hasLength(4));
    host.waiting[3].complete();
    await pumpEventQueue();
    expect(host.shown, [
      ('from the phone', null),
      ('one', null),
      ('one', null),
      ('two', null),
    ]);
    expect(host.rooms.messages.last['id'], unsent.id);
    host.controller.dispose();
  });

  test('a message that could not be sent is told as lost once', () async {
    final host = _SlowHost();
    await pumpEventQueue();
    var lost = 0;
    host.controller.onLost = () => lost++;
    host.controller.post('one', project: 'app');
    await pumpEventQueue();
    expect(lost, 0);
    host.waiting.single.completeError(StateError('gone'));
    await pumpEventQueue();
    host.controller.open('');
    await pumpEventQueue();
    expect(lost, 1);
    host.controller.dispose();
  });

  test('a message that arrived without an answer is not shown twice', () async {
    final host = _SlowHost();
    await pumpEventQueue();
    host.controller.post('one', project: 'app');
    await pumpEventQueue();
    final id = host.controller.messages.single.id;
    host.waiting.single.completeError(TimeoutException('late'));
    host.rooms.say('one', id: id);
    await pumpEventQueue();
    host.controller.refresh();
    await pumpEventQueue();
    expect(host.shown, [('one', null)]);
    host.controller.dispose();
  });

  test('what waits is sent and kept when the group chat closes', () async {
    final host = _SlowHost();
    final kept = <ManagementRoomOutgoing>[];
    host.controller.keepOutgoing(kept);
    await pumpEventQueue();
    host.controller
      ..post('one', project: 'app')
      ..post('two', project: 'app')
      ..dispose();
    await pumpEventQueue();
    host.waiting[0].completeError(StateError('gone'));
    await pumpEventQueue();
    host.waiting[1].complete();
    await pumpEventQueue();
    expect(host.rooms.messages.single['text'], 'two');
    expect(kept.single.text, 'one');
    expect(kept.single.problem, isNotNull);
  });

  test('it recovers after the Host was away', () async {
    final host = _SlowHost();
    await pumpEventQueue();
    host.away = true;
    host.controller.refresh();
    await pumpEventQueue();
    expect(host.controller.error, isNotNull);
    host.away = false;
    host.rooms.say('answer');
    host.controller.refresh();
    await pumpEventQueue();
    expect(host.controller.error, isNull);
    expect(host.shown, [('answer', null)]);

    // More than one page came in between. All of it joins what was there, so
    // whoever reads that does not lose the place.
    host.rooms.page = 2;
    for (final text in ['a', 'b', 'c']) {
      host.rooms.say(text);
    }
    host.controller.refresh();
    await pumpEventQueue();
    expect(host.shown.map((message) => message.$1), ['answer', 'a', 'b', 'c']);
    host.controller.dispose();
  });

  testWidgets('an open group chat shows what was never announced', (
    tester,
  ) async {
    final rooms = Rooms();
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    rooms.say(
      'Nobody told you',
      more: {'author': 'bot', 'authorName': 'Scout'},
    );
    await settle(tester);
    expect(find.text('Nobody told you'), findsNothing);
    await tester.pump(const Duration(seconds: 10));
    await settle(tester);
    expect(find.text('Nobody told you'), findsOneWidget);
    await close(tester);
  });
}
