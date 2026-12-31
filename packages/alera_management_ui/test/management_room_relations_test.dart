import 'package:alera_management/alera_management.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// What a Host of this version says about the room and its worker.
void _current(
  Rooms rooms, {
  Map<String, Object?>? activity,
  bool live = false,
}) {
  final before = rooms.host.answers['rooms']!;
  rooms.host.answers['rooms'] = (request) {
    final answer = managementJson(before(request));
    return {
      ...answer,
      'room': {
        ...managementJson(answer['room']),
        'showsRelations': true,
        'liveReplies': live,
        if (live)
          'live': [
            {
              'botId': bot,
              'name': 'Scout',
              'text': 'I look at **it**.',
              'tool': 'Read main.dart',
            },
          ],
        'workers': [
          {...rooms.work.single, 'activity': activity},
        ],
      },
    };
  };
  final page = rooms.host.answers['roomMessages']!;
  rooms.host.answers['roomMessages'] = (request) => {
    ...managementJson(page(request)),
    'assignments': [
      {...rooms.work.single, 'activity': activity},
    ],
  };
}

Future<void> _open(
  WidgetTester tester,
  Rooms rooms, {
  bool phone = false,
}) async {
  await tester.pumpWidget(rooms.panel(phone: phone));
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
}

Map<String, Object?> _told(String delivery) => {
  'author': 'user',
  'authorName': 'You',
  'target': {'kind': 'assignment', 'id': worker, 'name': 'Codex'},
  'delivery': delivery,
};

/// Several workers at once.
class _Busy extends Rooms {
  List<ManagementJson>? jobs;

  @override
  List<ManagementJson> get work => jobs ?? super.work;
}

void main() {
  testWidgets('a named Agent shows that it works on the message', (
    tester,
  ) async {
    final since = DateTime.now().toUtc().subtract(const Duration(minutes: 2));
    final rooms = Rooms()
      ..say('Older', more: _told('delivered'))
      ..say('Fix it', more: _told('delivered'));
    _current(
      rooms,
      activity: {'state': 'working', 'since': since.toIso8601String()},
    );
    await _open(tester, rooms);
    // Beside the last message it got, and for the whole chat.
    expect(find.text('Working'), findsOneWidget);
    expect(find.text('Codex · Fix the build · Working'), findsOneWidget);
    expect(find.textContaining('2m'), findsNWidgets(2));
    expect(find.textContaining('Delivered'), findsOneWidget);

    _current(rooms, activity: {'state': 'waiting', 'since': '$since'});
    rooms.changes.add(null);
    await settle(tester);
    expect(find.textContaining('Waits for Your Answer'), findsOneWidget);
    expect(
      find.text('1 Waiting for You · Codex · Fix the build'),
      findsOneWidget,
    );

    _current(rooms);
    rooms.changes.add(null);
    await settle(tester);
    expect(find.textContaining('Reports No Progress'), findsOneWidget);
    expect(find.textContaining('Working'), findsNothing);
    await close(tester);
  });

  testWidgets('everyone who works fits in one line that opens a list', (
    tester,
  ) async {
    final since = DateTime.now().toUtc().subtract(const Duration(minutes: 2));
    const second = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee';
    final opened = <String>[];
    final rooms = _Busy();
    rooms.jobs = [
      for (final (id, state) in [(worker, 'working'), (second, 'waiting')])
        {
          ...rooms.work.single,
          'id': id,
          'title': 'Job $state',
          'activity': {'state': state, 'since': '$since'},
        },
    ];
    await tester.pumpWidget(
      rooms.panel(
        openWorker: (item) async {
          opened.add(item.id);
          return true;
        },
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('1 Waiting for You'), findsOneWidget);
    expect(find.text('1 Working'), findsOneWidget);
    expect(find.textContaining('Job'), findsNothing);

    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    // It only opens. Whoever needs the user comes first.
    expect(opened, isEmpty);
    expect(
      tester.getTopLeft(find.text('Codex · Job waiting')).dy,
      lessThan(tester.getTopLeft(find.text('Codex · Job working')).dy),
    );
    await tester.tap(find.text('Open').first);
    await settle(tester);
    expect(opened, [second]);

    // One alone says what it does, and opens the same way.
    rooms.jobs = [rooms.jobs!.first];
    rooms.changes.add(null);
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(find.text('Codex · Job working · Working'), findsOneWidget);
    expect(find.text('Open'), findsNothing);
    await close(tester);
  });

  testWidgets('an answer to several messages shows and leads to each', (
    tester,
  ) async {
    final rooms = Rooms()..page = 20;
    rooms.say('Which port?', id: 'port');
    for (var i = 0; i < 50; i++) {
      rooms.say('Something else $i');
    }
    rooms.say(
      'Both are fine',
      id: 'answer',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'replyTo': 'name',
        'quote': {'authorName': 'You', 'text': 'Which name?'},
        'alsoAnswers': [
          {'messageId': 'port', 'authorName': 'You', 'text': 'Which port?'},
        ],
      },
    );
    _current(rooms);
    await _open(tester, rooms);
    await tester.tap(find.byTooltip('Jump to latest message'));
    await settle(tester);
    final port = find.byKey(const ValueKey('management-quote-answer-port'));
    final name = find.byKey(const ValueKey('management-quote-answer'));
    expect(tester.getTopLeft(port).dy, lessThan(tester.getTopLeft(name).dy));
    expect(find.text('You: Which port?'), findsOneWidget);
    expect(find.text('You: Which name?'), findsOneWidget);
    await tester.tap(port);
    for (var i = 0; i < 60; i++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    expect(find.text('Which port?').hitTestable(), findsOneWidget);
    expect(find.text('Both are fine').hitTestable(), findsNothing);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('a quote leads to its message, and the story shows it all', (
    tester,
  ) async {
    final rooms = Rooms()..page = 20;
    rooms.say('The first question', id: 'asked');
    for (var i = 0; i < 50; i++) {
      rooms.say('Something else $i');
    }
    rooms.say(
      'The answer',
      id: 'answer',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'replyTo': 'asked',
        'quote': {'authorName': 'You', 'text': 'The first question'},
      },
    );
    _current(rooms);
    rooms.host.answers['roomRelations'] = (request) => {
      'messages': [rooms.messages.first, rooms.messages.last],
      'hasMore': false,
      'assignments': <Object?>[],
    };
    await _open(tester, rooms);
    expect(find.text('The first question'), findsNothing);
    await tester.tap(find.byTooltip('Jump to latest message'));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('management-quote-answer')));
    for (var i = 0; i < 60; i++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    expect(find.text('The first question').hitTestable(), findsOneWidget);
    expect(find.text('The answer').hitTestable(), findsNothing);
    await tester.pump(const Duration(seconds: 3));

    // Back to the answer through the list of what belongs together.
    await tester.tap(
      find.text('The first question'),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show Related Messages'));
    await tester.pumpAndSettle();
    expect(find.text('Related Messages'), findsOneWidget);
    final related = find.byKey(const ValueKey('management-related-answer'));
    expect(
      tester.getTopLeft(related).dx,
      greaterThan(
        tester
            .getTopLeft(find.byKey(const ValueKey('management-related-asked')))
            .dx,
      ),
    );
    // In the chat itself, not above it.
    expect(find.byType(Dialog), findsNothing);
    await tester.tap(
      find.descendant(of: related, matching: find.textContaining('Scout · ')),
    );
    for (var i = 0; i < 90; i++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    expect(find.text('The answer').hitTestable(), findsOneWidget);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('on a phone the way back leads to where one was reading', (
    tester,
  ) async {
    final rooms = Rooms()..unread = 0;
    for (var i = 0; i < 40; i++) {
      rooms.say('Something else $i');
    }
    _current(rooms);
    var refuse = true;
    rooms.host.answers['roomRelations'] = (request) {
      if (refuse) throw StateError('gone');
      return {
        'messages': [rooms.messages[3], rooms.messages[20]],
      };
    };
    await _open(tester, rooms, phone: true);
    await tester.enterText(input, 'Not sent yet');
    await tester.drag(
      find.textContaining('Something else 39'),
      const Offset(0, 900),
    );
    await tester.pumpAndSettle();
    final shown = find.textContaining('Something else').hitTestable().at(1);
    final text = (tester.widget(shown) as Text).textSpan!.toPlainText();
    final at = tester.getTopLeft(shown);
    await tester.longPress(shown);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show Related Messages'));
    await tester.pumpAndSettle();
    expect(find.byType(BottomSheet), findsNothing);
    expect(find.byType(Dialog), findsNothing);
    refuse = false;
    await tester.tap(find.text('Try Again'));
    await tester.pumpAndSettle();
    expect(find.text('Something else 3'), findsOneWidget);
    expect(
      tester.getSize(find.byTooltip('Back to Messages')).height,
      greaterThanOrEqualTo(48),
    );
    // The app itself stays open.
    expect(await tester.binding.handlePopRoute(), isTrue);
    await tester.pumpAndSettle();
    expect(find.text('Related Messages'), findsNothing);
    expect(tester.getTopLeft(find.textContaining(text).hitTestable()), at);
    expect(tester.widget<TextField>(input).controller!.text, 'Not sent yet');
    await close(tester);
  });

  testWidgets('every message can be copied, and on a phone also in part', (
    tester,
  ) async {
    final copied = <String?>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String?);
        }
        return null;
      },
    );
    final rooms = Rooms()..report('Build fixed');
    _current(rooms);
    await _open(tester, rooms);
    await tester.tap(find.byTooltip('Copy message'));
    expect(copied, ['Build fixed']);
    await close(tester);

    await _open(tester, rooms, phone: true);
    await tester.longPress(find.text('Build fixed'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Select Text'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(SelectableText, 'Build fixed'), findsWidgets);
    expect(find.byType(BottomSheet), findsOneWidget);
    await close(tester);
  });

  testWidgets('a card answer is shown in its question, not as a second row', (
    tester,
  ) async {
    // Both are behind what was read: an own answer never counts as unread.
    final rooms = Rooms()..unread = 2;
    rooms.say(
      'Which database?',
      id: 'asked-card',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'question': {
          'open': false,
          'items': [
            {
              'question': 'Which database?',
              'multiple': false,
              'options': [
                {'label': 'SQLite'},
                {'label': 'Postgres'},
              ],
            },
          ],
          'answers': [
            [0],
          ],
          'own': ['Keep the local file.'],
          'answeredBy': {'id': 'card-answer'},
        },
      },
    );
    rooms.say(
      'COMPOSITE CARD ANSWER TEXT',
      id: 'card-answer',
      more: {'author': 'user', 'authorName': 'You', 'replyTo': 'asked-card'},
    );
    _current(rooms);
    await _open(tester, rooms);

    expect(
      find.byKey(const ValueKey('management-room-card-answer-card-answer')),
      findsOne,
    );
    expect(find.text('Keep the local file.'), findsOne);
    expect(find.text('COMPOSITE CARD ANSWER TEXT'), findsNothing);
    expect(find.text('Which database?'), findsOne);
    expect(find.byKey(const Key('management-room-unread')), findsOne);
    await close(tester);
  });

  testWidgets('a reply typed outside the card stays as its own message', (
    tester,
  ) async {
    final rooms = Rooms()..unread = 0;
    rooms.say(
      'Which database?',
      id: 'asked-outside',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'question': {
          'open': false,
          'items': [
            {
              'question': 'Which database?',
              'multiple': false,
              'options': [
                {'label': 'SQLite'},
                {'label': 'Postgres'},
              ],
            },
          ],
          'answers': null,
          'answeredBy': {'id': 'outside-reply', 'text': 'SQLite, with notes.'},
        },
      },
    );
    rooms.say(
      'SQLite, with notes.',
      id: 'outside-reply',
      more: {'author': 'user', 'authorName': 'You', 'replyTo': 'asked-outside'},
    );
    _current(rooms);
    await _open(tester, rooms);

    expect(find.byKey(const Key('management-room-answered-by')), findsOne);
    expect(find.text('SQLite, with notes.'), findsNWidgets(2));
    expect(find.byTooltip('Copy message'), findsWidgets);
    await close(tester);
  });

  testWidgets('an answer stays standalone when its question is not loaded', (
    tester,
  ) async {
    final rooms = Rooms()..unread = 0;
    rooms.say(
      'The archived answer text.',
      id: 'card-answer',
      more: {
        'author': 'user',
        'authorName': 'You',
        'replyTo': 'older-question',
      },
    );
    _current(rooms);
    await _open(tester, rooms);

    expect(find.text('The archived answer text.'), findsOne);
    await close(tester);
  });

  testWidgets('what an Agent says shows live only when it is chosen', (
    tester,
  ) async {
    final rooms = Rooms()..say('Go on');
    _current(rooms);
    final requests = <Map<String, Object?>>[];
    rooms.host.answers['setRoomLiveReplies'] = (request) {
      requests.add(request);
      _current(rooms, live: request['live'] == true);
      return {'saved': true};
    };
    await _open(tester, rooms);
    expect(find.text('Read main.dart'), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-replies')));
    await tester.pumpAndSettle();
    expect(find.text('Final Answers Only'), findsOneWidget);
    await tester.tap(find.text('Show Everything Live'), warnIfMissed: false);
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(requests, [
      {'live': true},
    ]);
    expect(find.text('Read main.dart'), findsOneWidget);
    expect(
      tester.getTopLeft(find.text('Read main.dart')).dy,
      greaterThan(tester.getTopLeft(find.text('Go on')).dy),
    );
    await close(tester);
  });
}
