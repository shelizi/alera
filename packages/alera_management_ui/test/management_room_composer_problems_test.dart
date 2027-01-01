import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_agents_test.dart' show Agents;
import 'management_room_several_bots_test.dart' hide main;
import 'management_rooms_test.dart' hide main;

/// What was chosen is neither dropped nor sent to someone else unasked.

const _other = '99999999-9999-4999-8999-999999999999';
const _takesNoFiles =
    'This Host does not take files now. Remove them to send only the text.';
const _oneBot = 'This Host sends to one Bot at a time. Keep only one.';
const _tooMany = 'A message can go to at most 10 Bots.';
const _noAgents = 'This Host cannot add Agents now. Choose someone else.';
const _notThere = 'Those who are not on this Host were removed. Choose again.';

const _retryFiles =
    'This Host does not take files now. Write the message again without them.';
const _retryBots =
    'This Host sends to one Bot at a time. Write to each Bot on its own.';
const _retryAgent = 'This Host cannot add Agents now. Write to someone else.';

final _attach = find.byKey(const Key('management-room-attach'));
final _removeFile = find.byTooltip('Remove Attachment');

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

ManagementJson _bot(String id, String name) => {
  'id': id,
  'name': name,
  'purpose': '',
  'avatar': 'robot',
  'pinned': false,
  'archived': false,
  'sessionIds': <Object?>[],
};

/// Another computer, which has a Bot of its own and not Scout.
Rooms _elsewhere() {
  final rooms = Rooms();
  rooms.host.answers['bots'] = (_) => {
    'revision': 1,
    'bots': [_bot(_other, 'Other')],
    'schedules': <Object?>[],
  };
  return rooms;
}

ManagementRoomsController _controller(Rooms rooms) {
  final made = ManagementRoomsController(
    rooms.host.client,
    rooms.changes.stream,
  )..open('');
  addTearDown(made.dispose);
  return made;
}

Widget _view(Rooms memory, ManagementRoomsController controller) => MaterialApp(
  home: Scaffold(
    body: SizedBox(
      width: 760,
      height: 588,
      child: ManagementRoomView(
        controller: controller,
        memory: memory.host.memory,
      ),
    ),
  ),
);

void main() {
  testWidgets('files wait while the Host does not take them', (tester) async {
    final rooms = SeveralBots(features: const ['attachments']);
    await _open(
      tester,
      rooms.panel(
        pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
      ),
    );
    await tester.tap(_attach);
    await settle(tester);
    await _write(tester, 'Read it');
    await _offers(tester, rooms, const []);
    expect(find.text(_takesNoFiles), findsOneWidget);
    await send(tester);
    expect(rooms.posted, isEmpty);
    expect(written(tester), 'Read it');
    expect(find.text('plan.md'), findsOneWidget);
    await tester.tap(_removeFile);
    await settle(tester);
    expect(find.text(_takesNoFiles), findsNothing);
    await send(tester);
    expect(rooms.posted.single['text'], 'Read it');
    expect(rooms.posted.single.containsKey('attachments'), isFalse);
    await close(tester);
  });

  testWidgets('several Bots are not sent to a Host that takes one', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel());
    await name(tester, '@Sco', 'Scout');
    await name(tester, '@Wri', 'Writer');
    await _write(tester, 'Hi');
    await _offers(tester, rooms, const ['undo']);
    expect(find.text(_oneBot), findsOneWidget);
    await send(tester);
    expect(rooms.posted, isEmpty);
    expect(written(tester), 'Hi');
    await tester.tap(
      find.descendant(of: chip(bot), matching: find.byType(IconButton)),
    );
    await settle(tester);
    expect(find.text(_oneBot), findsNothing);
    await send(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': writer});
    expect(rooms.posted.single.containsKey('alsoTo'), isFalse);
    await close(tester);
  });

  testWidgets('an eleventh Bot does not take the place of ten', (tester) async {
    final rooms = SeveralBots();
    final ids = [
      for (var i = 10; i <= 20; i++) '$i$i$i$i-1111-4111-8111-111111111111',
    ];
    rooms.host.answers['bots'] = (_) => {
      'revision': 1,
      'bots': [
        for (final (index, id) in ids.indexed) _bot(id, 'Bot${index + 10}'),
      ],
      'schedules': <Object?>[],
    };
    await _open(tester, rooms.panel());
    for (var i = 10; i <= 19; i++) {
      await name(tester, '@Bot$i', 'Bot$i');
    }
    await name(tester, '@Bot20', 'Bot20');
    await settle(tester);
    expect(find.text(_tooMany), findsOneWidget);
    for (final id in ids.take(10)) {
      expect(chip(id), findsOneWidget);
    }
    expect(chip(ids.last), findsNothing);
    // One that is chosen already may be named again.
    await name(tester, '@Bot10', 'Bot10');
    expect(chip(ids.first), findsOneWidget);
    expect(chip(ids[9]), findsOneWidget);
    // What the chat does by itself leaves the reason there.
    rooms.say('News', more: const {'author': 'bot', 'authorName': 'Bot10'});
    rooms.changes.add(null);
    await name(tester, '@Bot20', 'Bot20');
    await settle(tester);
    expect(find.text(_tooMany), findsOneWidget);
    await tester.tap(
      find.descendant(of: chip(ids.first), matching: find.byType(IconButton)),
    );
    await settle(tester);
    expect(find.text(_tooMany), findsNothing);
    await close(tester);
  });

  testWidgets('an Agent is not added by a Host that no longer can', (
    tester,
  ) async {
    final rooms = Agents()..host.memory.selectedRoom = '';
    await _open(tester, rooms.panel());
    await _write(tester, 'Go on @tidy');
    await settle(tester);
    await tester.tap(find.text('Tidy the docs'));
    await settle(tester);
    await _offers(tester, rooms, const []);
    expect(find.text(_noAgents), findsOneWidget);
    await send(tester);
    expect(rooms.followed, isEmpty);
    expect(rooms.posted, isEmpty);
    expect(written(tester), 'Go on ');
    await tester.tap(find.byTooltip('Remove Recipient'));
    await settle(tester);
    expect(find.text(_noAgents), findsNothing);
    await send(tester);
    expect(rooms.posted.single['target'], isNull);
    await close(tester);
  });

  testWidgets('who is not on another Host is removed, not the words', (
    tester,
  ) async {
    final here = SeveralBots();
    final there = _elsewhere();
    await _open(tester, _view(here, _controller(here)));
    await name(tester, '@Sco', 'Scout');
    await _write(tester, 'Look at it');
    await _open(tester, _view(here, _controller(there)));
    expect(written(tester), 'Look at it');
    expect(find.text('To: Scout'), findsNothing);
    expect(find.text(_notThere), findsOneWidget);
    await send(tester);
    expect(there.posted.single['target'], isNull);
    await close(tester);
  });

  testWidgets('who is also on the new Host stays', (tester) async {
    final here = SeveralBots();
    final again = SeveralBots();
    await _open(tester, _view(here, _controller(here)));
    await name(tester, '@Sco', 'Scout');
    await name(tester, '@Wri', 'Writer');
    await _write(tester, 'Look at it');
    await _open(tester, _view(here, _controller(again)));
    expect(chip(bot), findsOneWidget);
    expect(chip(writer), findsOneWidget);
    expect(find.text(_notThere), findsNothing);
    await send(tester);
    expect(again.posted.single['alsoTo'], [writer]);
    await close(tester);
  });

  testWidgets('nobody is removed or sent to before the new Host is read', (
    tester,
  ) async {
    final here = SeveralBots();
    final there = _elsewhere();
    final read = Completer<void>();
    final bots = there.host.answers['bots']!;
    there.host.answers['bots'] = (request) async {
      await read.future;
      return await bots(request);
    };
    await _open(tester, _view(here, _controller(here)));
    await name(tester, '@Sco', 'Scout');
    await _write(tester, 'Look at it');
    await _open(tester, _view(here, _controller(there)));
    expect(find.text('To: Scout'), findsOneWidget);
    await send(tester);
    expect(there.posted, isEmpty);
    expect(written(tester), 'Look at it');
    read.complete();
    await settle(tester);
    expect(find.text('To: Scout'), findsNothing);
    await close(tester);
  });

  testWidgets('a new client of the same controller is checked too', (
    tester,
  ) async {
    final here = SeveralBots();
    final there = _elsewhere();
    final controller = _controller(here);
    await _open(tester, _view(here, controller));
    await name(tester, '@Sco', 'Scout');
    await _write(tester, 'Look at it');
    controller.client = there.host.client;
    await _open(tester, _view(here, controller));
    expect(written(tester), 'Look at it');
    expect(find.text('To: Scout'), findsNothing);
    expect(find.text(_notThere), findsOneWidget);
    await close(tester);
  });

  Future<void> retry(WidgetTester tester) async {
    await tester.tap(find.text('Retry'));
    await settle(tester);
  }

  testWidgets('a retry does not leave the files behind', (tester) async {
    final rooms = SeveralBots(features: const ['attachments']);
    final post = rooms.host.answers['postRoomMessage']!;
    var lost = true;
    final tried = <ManagementJson>[];
    rooms.host.answers['postRoomMessage'] = (request) {
      tried.add(request);
      if (lost) throw StateError('gone');
      return post(request);
    };
    await _open(
      tester,
      rooms.panel(
        pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
      ),
    );
    await tester.tap(_attach);
    await settle(tester);
    await _write(tester, 'Read it');
    await send(tester);
    lost = false;
    await _offers(tester, rooms, const []);
    await retry(tester);
    expect(tried, hasLength(1));
    expect(find.text(_retryFiles), findsOneWidget);
    // Its arrival was never confirmed, so it leaves again by itself.
    await _offers(tester, rooms, const ['attachments']);
    expect(tried.last['attachments'], tried.first['attachments']);
    expect(tried, hasLength(2));
    await close(tester);
  });

  testWidgets('a retry does not go to fewer Bots', (tester) async {
    final rooms = SeveralBots();
    var tried = 0;
    rooms.host.answers['postRoomMessage'] = (request) {
      tried++;
      throw StateError('gone');
    };
    await _open(tester, rooms.panel());
    await name(tester, '@Sco', 'Scout');
    await name(tester, '@Wri', 'Writer');
    await _write(tester, 'Hi');
    await send(tester);
    await _offers(tester, rooms, const []);
    await retry(tester);
    expect(tried, 1);
    expect(find.text(_retryBots), findsOneWidget);
    await close(tester);
  });

  testWidgets('a retry does not add an Agent the Host cannot add', (
    tester,
  ) async {
    final rooms = Agents()
      ..host.memory.selectedRoom = ''
      ..refuse = true;
    await _open(tester, rooms.panel());
    await _write(tester, 'Go on @tidy');
    await settle(tester);
    await tester.tap(find.text('Tidy the docs'));
    await settle(tester);
    await send(tester);
    expect(rooms.followed, hasLength(1));
    rooms.refuse = false;
    await _offers(tester, rooms, const []);
    await retry(tester);
    expect(rooms.followed, hasLength(1));
    expect(rooms.posted, isEmpty);
    expect(find.text(_retryAgent), findsOneWidget);
    await close(tester);
  });

  testWidgets('a retry before the Host has told sends everything', (
    tester,
  ) async {
    final rooms = SeveralBots(features: const ['attachments', 'severalBots']);
    final tried = <ManagementJson>[];
    rooms.host.answers['postRoomMessage'] = (request) {
      tried.add(request);
      throw StateError('gone');
    };
    await _open(
      tester,
      rooms.panel(
        pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
      ),
    );
    await name(tester, '@Sco', 'Scout');
    await name(tester, '@Wri', 'Writer');
    await tester.tap(_attach);
    await settle(tester);
    await _write(tester, 'Read it');
    await send(tester);
    final read = rooms.host.answers['rooms']!;
    rooms.host.answers['rooms'] = (request) =>
        {...read(request) as ManagementJson}..remove('room');
    rooms.changes.add(null);
    await settle(tester);
    await retry(tester);
    expect(tried, hasLength(2));
    expect(tried.last['attachments'], tried.first['attachments']);
    expect(tried.last['alsoTo'], tried.first['alsoTo']);
    expect(find.text(_retryFiles), findsNothing);
    expect(find.text(_retryBots), findsNothing);
    await close(tester);
  });

  for (final (what, more, problem) in [
    (
      'files',
      {
        'attachments': [
          {'name': 'plan.md', 'path': r'C:\work\plan.md', 'image': false},
        ],
      },
      _retryFiles,
    ),
    (
      'several Bots',
      {
        'targets': [
          {'kind': 'bot', 'id': bot, 'name': 'Scout', 'delivery': 'failed'},
          {'kind': 'bot', 'id': writer, 'name': 'Writer', 'delivery': 'failed'},
        ],
      },
      _retryBots,
    ),
  ]) {
    testWidgets('a stored message with $what is not retried there', (
      tester,
    ) async {
      final rooms = SeveralBots(features: const []);
      var tried = 0;
      rooms.host.answers['retryRoomMessage'] = (_) {
        tried++;
        return {'saved': true};
      };
      rooms.say(
        'Stored',
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'failed',
          'target': {'kind': 'bot', 'id': bot, 'name': 'Scout'},
          ...more,
        },
      );
      await _open(tester, rooms.panel());
      await tester.tap(find.text('Retry').first);
      await settle(tester);
      expect(tried, 0);
      expect(find.text(problem), findsOneWidget);
      await close(tester);
    });
  }
}
