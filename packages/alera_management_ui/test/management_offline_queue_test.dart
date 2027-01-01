import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _send = Key('management-room-send');

class _Kept implements ManagementPlaceStore {
  String? saved;
  @override
  String? load() => saved;
  @override
  void save(String value) => saved = value;
}

Rooms _rooms() => Rooms()
  ..say('Hello there', id: 'one')
  ..host.memory.selectedRoom = '';

Future<void> _write(WidgetTester tester, String text) async {
  await tester.enterText(input, text);
  await settle(tester);
  await tester.tap(find.byKey(_send));
  await settle(tester);
}

String _draft(WidgetTester tester) =>
    tester.widget<TextField>(input).controller!.text;

void main() {
  testWidgets('three messages written offline leave as one, in order', (
    tester,
  ) async {
    final rooms = _rooms();
    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    for (final text in ['first', 'second', 'third']) {
      await _write(tester, text);
      expect(_draft(tester), isEmpty);
    }
    expect(rooms.posted, isEmpty);
    expect(find.textContaining('Waiting for Connection'), findsNWidgets(3));

    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(rooms.posted.single['text'], 'first\n\nsecond\n\nthird');
    expect(find.textContaining('Waiting for Connection'), findsNothing);
    await close(tester);
  });

  testWidgets('a waiting message can be dropped or written again', (
    tester,
  ) async {
    final rooms = _rooms();
    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    for (final text in ['keep', 'drop', 'change']) {
      await _write(tester, text);
    }
    await tester.tap(find.widgetWithText(TextButton, 'Cancel').at(1));
    await settle(tester);
    await tester.tap(find.widgetWithText(TextButton, 'Edit').first);
    await settle(tester);
    expect(_draft(tester), 'change');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(rooms.posted.single['text'], 'keep');
    expect(_draft(tester), 'change');
    await close(tester);
  });

  testWidgets('an unanswered message is sent again with the same ID', (
    tester,
  ) async {
    final rooms = _rooms();
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    final answer = rooms.host.answers['postRoomMessage']!;
    final tried = <Object?>[];
    rooms.host.answers['postRoomMessage'] = (request) {
      tried.add(request['messageId']);
      throw const _Lost();
    };
    await _write(tester, 'on its way');
    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    await _write(tester, 'written later');

    rooms.host.answers['postRoomMessage'] = answer;
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(
      [for (final post in rooms.posted) post['text']],
      ['on its way', 'written later'],
    );
    expect(rooms.posted.first['messageId'], tried.single);
    await close(tester);
  });

  testWidgets('an answer to a Bot can wait for the connection', (tester) async {
    final rooms = _rooms()
      ..say(
        'From the lead',
        id: 'two',
        more: {'author': bot, 'authorName': 'Scout'},
      );
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(arrow.first);
    await settle(tester);

    // A phone has another client once the connection is gone.
    final gone = ManagementAgentClient.mobile(
      (_, _, _) async => throw const _Lost(),
    );
    await tester.pumpWidget(rooms.panel(connected: false, client: gone));
    await settle(tester);
    await _write(tester, 'answered offline');
    expect(_draft(tester), isEmpty);
    final waiting = rooms.host.memory.roomOutgoing.single;
    expect(waiting.replyTo, isNotNull);

    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(rooms.posted.single['text'], 'answered offline');
    await close(tester);
  });

  testWidgets('what waits is still there after a restart, and only for its '
      'owner', (tester) async {
    final store = _Kept();
    final rooms = _rooms();
    rooms.host.memory.keepWaitingIn(store, owner: 'mine');
    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    await _write(tester, 'before the app was closed');
    await close(tester);

    final other = _rooms();
    other.host.memory.keepWaitingIn(store, owner: 'somebody else');
    await other.host.memory.waitingReady;
    expect(other.host.memory.roomOutgoing, isEmpty);

    final restarted = _rooms();
    restarted.host.memory.keepWaitingIn(store, owner: 'mine');
    await tester.pumpWidget(restarted.panel());
    await settle(tester);
    expect(restarted.posted.single['text'], 'before the app was closed');
    expect(store.saved, isNot(contains('before the app')));
    await close(tester);
  });

  test('losing access drops what waits, also while it is being read', () async {
    final store = _Kept()
      ..saved = managementEncodeWaiting('mine', [
        ManagementRoomOutgoing(
          id: 'a',
          text: 'private',
          projectId: '',
          sentAt: DateTime(2027),
        ),
      ]);
    final memory = ManagementSessionMemory()
      ..keepWaitingIn(store, owner: 'mine')
      ..clear();
    await memory.saveWaiting();
    expect(memory.roomOutgoing, isEmpty);
    expect(store.saved, isNot(contains('private')));
  });

  test('without room the words are kept and a lost file is told', () {
    final saved = managementEncodeWaiting('mine', [
      ManagementRoomOutgoing(
        id: 'a',
        text: 'look',
        projectId: '',
        attachments: [ManagementAttachment(name: 'a.txt', bytes: Uint8List(3))],
        sentAt: DateTime(2027),
      )..waiting = true,
    ]);
    final restored = managementDecodeWaiting(
      'mine',
      managementWaitingWithoutFiles(saved),
    ).single;
    expect(restored.text, 'look');
    expect(restored.attachments, isEmpty);
    expect(restored.waiting, isFalse);
    expect(restored.problem, contains('could not be kept'));
  });

  test('only messages for the same readers are joined', () {
    ManagementRoomOutgoing message(
      String id, {
      String project = 'app',
      String? to,
      String? replyTo,
      String? text,
    }) => ManagementRoomOutgoing(
      id: id,
      text: text ?? id,
      projectId: project,
      target: to == null ? null : (bot: true, id: to, name: to),
      replyTo: replyTo,
      sentAt: DateTime(2027),
    );
    var next = 0;
    final merged = managementMergeWaiting([
      message('a'),
      message('b'),
      message('c', to: 'scout'),
      message('d', to: 'scout'),
      message('e', to: 'scout', replyTo: 'x'),
      message('f', project: 'site'),
      message('g'),
      message('h', text: 'h' * managementBotMessageBytes),
    ], () => 'joined-${++next}');
    expect(
      [for (final each in merged) each.text.substring(0, 1)],
      ['a', 'c', 'e', 'f', 'g', 'h'],
    );
    expect(merged.first.text, 'a\n\nb');
    expect(merged[1].id, 'joined-2');
    expect(merged[2].id, 'e');
  });
}

class _Lost implements Exception {
  const _Lost();
}
