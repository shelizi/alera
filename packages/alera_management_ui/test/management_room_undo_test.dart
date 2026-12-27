import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  late Rooms rooms;
  late List<String> asked;

  Map<String, Object?> sentTo(Map<String, Object?> state) => {
    'author': 'user',
    'authorName': 'You',
    'target': {'kind': 'bot', 'id': bot, 'name': 'Scout'},
    ...state,
  };

  setUp(() {
    asked = [];
    rooms = Rooms()
      ..extra = {
        'features': ['undo', 'recall'],
        'undoSeconds': 3,
      };
    rooms.host.memory.selectedRoom = '';
    rooms.host.answers['cancelRoomMessage'] = (request) {
      asked.add('cancel ${request['messageId']}');
      if (rooms.refuse) throw StateError('on its way');
      return {'saved': true};
    };
    rooms.host.answers['recallRoomMessage'] = (request) {
      asked.add('recall ${request['messageId']}');
      rooms.messages.last['recall'] = 'delivered';
      return {'saved': true};
    };
    rooms.host.answers['setRoomUndo'] = (request) {
      asked.add('undo ${request['enabled']}');
      rooms.extra = {
        ...rooms.extra,
        'undoSeconds': request['enabled'] == true ? 3 : 0,
      };
      return {'saved': true};
    };
  });

  Future<void> open(WidgetTester tester) async {
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
  }

  String draft(WidgetTester tester) =>
      tester.widget<TextField>(input).controller!.text;

  testWidgets('undo brings the words back before what was written since', (
    tester,
  ) async {
    rooms.host.answers['postRoomMessage'] = (request) {
      rooms.posted.add(request);
      rooms.say(
        request['text'] as String,
        id: request['messageId'] as String,
        more: sentTo({
          'delivery': 'queued',
          'heldUntil': '2026-12-25T10:00:03Z',
        }),
      );
      return {'message': rooms.messages.last};
    };
    await open(tester);
    await tester.enterText(input, 'Delete it all');
    await tester.pump();
    await tester.tap(find.byKey(const Key('management-room-send')));
    await settle(tester);
    expect(rooms.posted.single['undo'], true);
    expect(find.text('Sending…'), findsOneWidget);
    expect(find.text('Cancel'), findsNothing);
    expect(find.text('Send Now'), findsNothing);
    await tester.enterText(input, 'next');
    await tester.pump();
    await tester.tap(find.text('Undo'));
    await settle(tester);
    expect(asked, ['cancel ${rooms.posted.single['messageId']}']);
    expect(draft(tester), 'Delete it all\nnext');
    expect(find.text('Sending…'), findsNothing);
    await close(tester);
  });

  testWidgets('a message that already left stays when undo comes too late', (
    tester,
  ) async {
    rooms
      ..refuse = true
      ..say(
        'Too late',
        more: sentTo({'delivery': 'queued', 'heldUntil': 'soon'}),
      );
    await open(tester);
    await tester.tap(find.text('Undo'));
    await settle(tester);
    expect(find.textContaining('Too late', findRichText: true), findsOneWidget);
    expect(draft(tester), isEmpty);
    expect(find.text('The message is already on its way.'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a message that arrived is taken back once', (tester) async {
    rooms.say('Wrong Bot', more: sentTo({'delivery': 'answering'}));
    await open(tester);
    await tester.tap(find.text('Take Back'));
    await settle(tester);
    expect(asked, ['recall message-1']);
    expect(find.text('Asked to Ignore This'), findsOneWidget);
    expect(find.text('Take Back'), findsNothing);
    await close(tester);
  });

  testWidgets('waiting before sending can be switched off', (tester) async {
    rooms.extra = {...rooms.extra, 'liveReplies': false};
    await open(tester);
    await tester.tap(find.byKey(const Key('management-room-replies')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-room-undo')));
    await tester.pumpAndSettle();
    expect(asked, ['undo false']);
    await tester.enterText(input, 'At once');
    await tester.pump();
    await tester.tap(find.byKey(const Key('management-room-send')));
    await settle(tester);
    expect(rooms.posted.single.containsKey('undo'), false);
    await close(tester);
  });

  testWidgets('an older Host offers neither', (tester) async {
    rooms
      ..extra = {'liveReplies': false}
      ..say('Sent', more: sentTo({'delivery': 'answering'}));
    await open(tester);
    expect(find.text('Take Back'), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-replies')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('management-room-undo')), findsNothing);
    await close(tester);
  });
}
