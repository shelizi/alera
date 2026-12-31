import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_agents_test.dart' show Agents;
import 'management_room_board_test.dart' show Board, card;
import 'management_room_several_bots_test.dart' hide main;
import 'management_rooms_test.dart' hide main;

/// Rules of the composer that a move of its state must keep.

final _attach = find.byKey(const Key('management-room-attach'));
final _removeFile = find.byTooltip('Remove Attachment');

/// Changes what the Host offers while the chat is open.
Future<void> _offers(
  WidgetTester tester,
  Rooms rooms,
  List<String> features,
) async {
  rooms.extra = {...rooms.extra, 'features': features};
  rooms.changes.add(null);
  await settle(tester);
}

Future<void> _open(WidgetTester tester, Widget panel) async {
  await tester.pumpWidget(panel);
  await settle(tester);
}

Future<void> _write(WidgetTester tester, String text) async {
  await tester.enterText(input, text);
  await settle(tester);
}

Future<void> _key(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await settle(tester);
}

void main() {
  testWidgets('without its first name the message goes to the second one', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel(phone: true));
    await name(tester, '@Sco', 'Scout');
    await name(tester, '${written(tester)}@Wri', 'Writer');
    // One change at a time, as a finger makes them.
    await _write(tester, '@Scou @Writer ');
    expect(written(tester).trim(), '@Writer');
    await _write(tester, '${written(tester)}Go on');
    await send(tester);
    expect(rooms.posted.single['text'], 'Go on');
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': writer});
    expect(rooms.posted.single.containsKey('alsoTo'), isFalse);
    await close(tester);
  });

  testWidgets('without any of its names the message is for nobody chosen', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel(phone: true));
    await name(tester, '@Sco', 'Scout');
    await name(tester, '${written(tester)}@Wri', 'Writer');
    await _write(tester, '@Scout @Write ');
    expect(written(tester).trim(), '@Scout');
    await _write(tester, '@Scou${written(tester).substring('@Scout'.length)}');
    expect(written(tester).trim(), isEmpty);
    await _write(tester, '${written(tester)}Go on');
    await send(tester);
    expect(rooms.posted.single['text'], 'Go on');
    expect(rooms.posted.single['target'], isNull);
    expect(rooms.posted.single.containsKey('alsoTo'), isFalse);
    await close(tester);
  });

  testWidgets('an Agent whose name was deleted is not added', (tester) async {
    final rooms = Agents()..host.memory.selectedRoom = '';
    await _open(tester, rooms.panel(expanded: false, phone: true));
    await _write(tester, 'Go on @tidy');
    await settle(tester);
    await tester.tap(find.text('Tidy the docs'));
    await settle(tester);
    expect(written(tester), 'Go on @Tidy the docs ');
    await _write(tester, 'Go on @Tidy the doc');
    await send(tester);
    expect(rooms.followed, isEmpty);
    expect(rooms.posted.single['target'], isNull);
    await close(tester);
  });

  for (final phone in [false, true]) {
    testWidgets('another controller keeps the draft, phone $phone', (
      tester,
    ) async {
      final rooms = SeveralBots(features: const ['attachments']);
      ManagementRoomsController controller() {
        final made = ManagementRoomsController(
          rooms.host.client,
          rooms.changes.stream,
        )..open('');
        addTearDown(made.dispose);
        return made;
      }

      Widget view(ManagementRoomsController controller) => MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: phone ? 400 : 760,
            height: 588,
            child: ManagementRoomView(
              controller: controller,
              memory: rooms.host.memory,
              touch: phone,
              canDecide: !phone,
              pickFiles: () async => [
                ManagementAttachment.file(r'C:\work\plan.md'),
              ],
            ),
          ),
        ),
      );

      final first = controller();
      final second = controller();
      await _open(tester, view(first));
      expect(first.confirmTakenOver, isNotNull);
      await name(tester, '@Sco', 'Scout');
      await _write(tester, phone ? '@Scout Look at it' : 'Look at it');
      await tester.tap(_attach);
      await settle(tester);

      await _open(tester, view(second));
      expect(first.confirmTakenOver, isNull);
      expect(second.confirmTakenOver, isNotNull);
      expect(written(tester), 'Look at it');
      expect(find.text('plan.md'), findsOneWidget);
      // A phone writes to the lead again. A computer keeps the name.
      expect(chip(bot), findsNothing);
      expect(find.text('To: Scout'), phone ? findsNothing : findsOneWidget);
      await send(tester);
      expect(first.lastSent, isNull);
      expect(second.lastSent, isNotNull);
      expect(
        rooms.posted.single['target'],
        phone ? isNull : {'kind': 'bot', 'id': bot},
      );
      await close(tester);
    });
  }

  testWidgets('a Host that stops taking several Bots gets one new name', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel());
    await name(tester, '@Sco', 'Scout');
    await _offers(tester, rooms, const ['undo']);
    await name(tester, '@Wri', 'Writer');
    expect(chip(bot), findsNothing);
    await _write(tester, 'Hi');
    await send(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': writer});
    expect(rooms.posted.single.containsKey('alsoTo'), isFalse);
    await close(tester);
  });

  testWidgets('a Host that stops taking files gets the words alone', (
    tester,
  ) async {
    final rooms = SeveralBots(features: const ['attachments']);
    await _open(
      tester,
      rooms.panel(
        pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
      ),
    );
    await tester.tap(_attach);
    await settle(tester);
    expect(_removeFile, findsOneWidget);
    await _offers(tester, rooms, const []);
    expect(_attach, findsNothing);
    expect(_removeFile, findsNothing);
    // The files alone are no message now.
    await send(tester);
    expect(rooms.posted, isEmpty);
    await _write(tester, 'Read it');
    await send(tester);
    expect(rooms.posted.single.containsKey('attachments'), isFalse);
    await close(tester);
  });

  testWidgets('Agents leave the names when the Host stops offering them', (
    tester,
  ) async {
    final rooms = Agents()..host.memory.selectedRoom = '';
    await _open(tester, rooms.panel());
    await _write(tester, '@tidy');
    await settle(tester);
    expect(find.text('Tidy the docs'), findsOneWidget);
    await _offers(tester, rooms, const []);
    expect(find.text('Tidy the docs'), findsNothing);
    await close(tester);
  });

  testWidgets('the board closes when the Host stops offering it', (
    tester,
  ) async {
    final rooms = Board()..host.memory.selectedRoom = '';
    await _open(tester, rooms.panel());
    await tester.tap(find.byKey(const Key('management-room-board')));
    await settle(tester);
    expect(card('asks'), findsOneWidget);
    await _offers(tester, rooms, const []);
    expect(card('asks'), findsNothing);
    expect(find.byKey(const Key('management-room-board')), findsNothing);
    await close(tester);
  });

  testWidgets('the chosen name stays chosen when the list is read again', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel());
    await _write(tester, '@');
    await _key(tester, LogicalKeyboardKey.arrowDown);
    rooms.changes.add(null);
    await settle(tester);
    await _key(tester, LogicalKeyboardKey.enter);
    expect(find.text('To: Writer'), findsOneWidget);
    await close(tester);
  });

  testWidgets('Escape hides the names until something else is written', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel());
    await _write(tester, '@Wri');
    expect(find.text('Writer'), findsOneWidget);
    await _key(tester, LogicalKeyboardKey.escape);
    rooms.changes.add(null);
    await settle(tester);
    expect(find.text('Writer'), findsNothing);
    await _write(tester, '@Writ');
    expect(find.text('Writer'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a result of work a Bot gave is answered to that Bot', (
    tester,
  ) async {
    final rooms = SeveralBots()
      ..owner = bot
      ..report('Build fixed');
    await _open(tester, rooms.panel());
    await tester.tap(arrow.first);
    await settle(tester);
    expect(find.text('To: Scout'), findsOneWidget);
    await close(tester);
  });

  testWidgets('an answer takes the project of what it answers', (tester) async {
    final rooms = SeveralBots()..report('Build fixed');
    await _open(tester, rooms.panel());
    await _write(tester, '#si');
    await _key(tester, LogicalKeyboardKey.enter);
    final about = find.byKey(const Key('management-project-tag'));
    expect(tester.widget<Text>(about).data, '# SITE');
    await tester.tap(arrow.first);
    await settle(tester);
    expect(tester.widget<Text>(about).data, '# APP');
    await _write(tester, 'Why');
    await send(tester);
    expect(rooms.posted.single['projectId'], 'app');
    expect(rooms.posted.single['replyTo'], 'message-1');
    await close(tester);
  });

  testWidgets('a message that cannot leave stays with its recipient', (
    tester,
  ) async {
    final rooms = SeveralBots()..old = true;
    await _open(tester, rooms.panel());
    await name(tester, '@Sco', 'Scout');
    await _write(tester, 'Hello');
    await send(tester);
    expect(rooms.posted, isEmpty);
    expect(written(tester), 'Hello');
    expect(find.text('To: Scout'), findsOneWidget);
    await close(tester);
  });

  testWidgets('undo after writing more keeps who that is for', (tester) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel());
    await name(tester, '@Sco', 'Scout');
    await _write(tester, 'Stop');
    await send(tester);
    await name(tester, '@Wri', 'Writer');
    await _write(tester, 'next');
    await tester.tap(find.text('Undo'));
    await settle(tester);
    expect(written(tester), 'Stop\nnext');
    expect(find.text('To: Writer'), findsOneWidget);
    await send(tester);
    expect(rooms.posted.last['target'], {'kind': 'bot', 'id': writer});
    await close(tester);
  });
}
