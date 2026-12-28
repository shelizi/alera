import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_rooms_controller.dart';
import 'package:flutter_test/flutter_test.dart';

/// A Host whose answers a test writes, and that sends only what changed.
class _Host {
  final changes = StreamController<String?>.broadcast();
  final asked = <(String, Map<String, Object?>)>[];
  final answers = <String, ManagementJson>{};
  bool knowsUpdates = true;

  Future<Object?> request(
    String method,
    Map<String, Object?> payload,
    Duration? _,
  ) async {
    final name = method.split('.').last;
    asked.add((name, payload));
    if (name == 'bots') return {'bots': <Object?>[], 'revision': 1};
    if (payload.containsKey('have') && !knowsUpdates) {
      throw StateError('Invalid room request field.');
    }
    return answers[name]!;
  }
}

ManagementJson _message(int n, String text, {String author = 'bot'}) => {
  'sequence': n,
  'id': 'm$n',
  'projectId': 'p',
  'author': author,
  if (author == 'bot') 'authorId': 'b',
  'authorName': 'Scout',
  'text': text,
  'createdAt': '2026-12-28T10:00:00Z',
};

ManagementJson _page(List<ManagementJson> messages, {String? version}) => {
  'version': ?version,
  'messages': messages,
  'assignments': <Object?>[],
  'hasMore': false,
};

ManagementJson _rooms(String? text, {String tool = ''}) => {
  'rooms': [
    {'projectId': 'p', 'name': 'App'},
  ],
  'room': {
    'workers': <Object?>[],
    'features': ['updates'],
    'liveReplies': true,
    'live': [
      if (text != null)
        {'botId': 'b', 'name': 'Scout', 'text': text, 'tool': tool},
    ],
  },
};

void main() {
  late _Host host;
  late ManagementRoomsController rooms;

  Future<void> changed(WidgetTester tester) async {
    host.changes.add(null);
    await tester.pump();
    await tester.pump();
  }

  Future<void> start(WidgetTester tester) async {
    host = _Host();
    host.answers['rooms'] = _rooms('I look');
    host.answers['roomMessages'] = _page([_message(1, 'Hi', author: 'user')]);
    rooms = ManagementRoomsController(
      ManagementAgentClient(host.request),
      host.changes.stream,
    );
    addTearDown(rooms.dispose);
    rooms.open('');
    await tester.pump();
    await tester.pump();
  }

  List<String> shown() => [
    for (final message in rooms.messages) message.text,
    for (final reply in rooms.live) reply.text,
  ];

  testWidgets('words stay until their message is there', (tester) async {
    await start(tester);
    expect(shown(), ['Hi', 'I look']);

    // A tool begins before the Host has stored what was said.
    host.answers['rooms'] = _rooms('', tool: 'Read');
    await changed(tester);
    expect(shown(), ['Hi', 'I look']);
    host.answers['rooms'] = _rooms('So');
    await changed(tester);
    expect(shown(), ['Hi', 'I look\n\nSo']);

    host.answers['roomMessages'] = _page([
      _message(1, 'Hi', author: 'user'),
      _message(2, 'I look'),
    ]);
    await changed(tester);
    expect(shown(), ['Hi', 'I look', 'So']);

    // What never becomes a message does not stay for ever.
    host.answers['rooms'] = _rooms(null);
    await changed(tester);
    expect(shown(), ['Hi', 'I look', 'So']);
    for (var look = 0; look < 10; look++) {
      await tester.pump(const Duration(seconds: 1));
      await tester.pump();
    }
    expect(shown(), ['Hi', 'I look']);
  });

  testWidgets('only what changed is read', (tester) async {
    await start(tester);
    host.answers['roomMessages'] = _page([
      _message(1, 'Hi', author: 'user'),
      _message(2, 'I look'),
    ], version: 'one');
    await changed(tester);
    host.answers['roomMessages'] = {
      'version': 'two',
      'base': 'one',
      'change': {
        'keys': {
          'messages': {
            'items': [_message(3, 'Done')],
            'order': ['m2', 'm3'],
          },
        },
      },
    };
    host.asked.clear();
    await changed(tester);
    expect(
      host.asked.where((asked) => asked.$1 == 'roomMessages').single.$2['have'],
      'one',
    );
    expect(rooms.messages.map((message) => message.text), [
      'Hi',
      'I look',
      'Done',
    ]);

    // Nothing is told when nothing changed.
    host.answers['roomMessages'] = {'version': 'two', 'base': 'two'};
    host.answers['rooms'] = _rooms('I look');
    await changed(tester);
    var told = 0;
    rooms.addListener(() => told++);
    await changed(tester);
    expect(told, 0);

    // It does not have that one, so it asks for all of it.
    host.answers['roomMessages'] = {'version': 'four', 'base': 'three'};
    host.asked.clear();
    await changed(tester);
    expect(
      [
        for (final (name, payload) in host.asked)
          if (name == 'roomMessages') payload['have'],
      ],
      ['two', ''],
    );
  });

  testWidgets('an older Host is not asked for changes twice', (tester) async {
    await start(tester);
    host.knowsUpdates = false;
    host.answers['rooms'] = {
      ..._rooms(null),
      'room': {'workers': <Object?>[], 'features': <Object?>[]},
    };
    await changed(tester);
    host.asked.clear();
    await changed(tester);
    await changed(tester);
    expect(host.asked.where((asked) => asked.$2.containsKey('have')), isEmpty);
    expect(rooms.error, isNull);
    expect(rooms.messages.single.text, 'Hi');
    // The words of the last answer are looked for a few seconds more.
    for (var look = 0; look < 10; look++) {
      await tester.pump(const Duration(seconds: 1));
    }
    expect(rooms.live, isEmpty);
  });

  testWidgets('a filter does not start with nothing', (tester) async {
    await start(tester);
    rooms.open('p');
    expect(rooms.messages, isEmpty);
    await tester.pump();
    await tester.pump();
    rooms.open('');
    expect(rooms.messages.single.text, 'Hi');
    expect(rooms.loaded, isFalse);
    await tester.pump();
    await tester.pump();
    expect(rooms.loaded, isTrue);
  });
}
