import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_rooms_controller.dart';
import 'package:flutter_test/flutter_test.dart';

/// A Host whose answers a test writes, and that sends only what changed.
class _Host {
  final changes = StreamController<String?>.broadcast();
  final asked = <(String, Map<String, Object?>)>[];
  final answers = <String, ManagementJson>{};

  /// Holds the answer about the rooms back.
  Completer<void>? slowRooms;
  bool knowsUpdates = true;

  /// What every request ends with instead of an answer.
  Object? failure;

  /// Requests that take too long.
  Set<String> slow = const {};

  Future<Object?> request(
    String method,
    Map<String, Object?> payload,
    Duration? _,
  ) async {
    final name = method.split('.').last;
    asked.add((name, payload));
    if (failure case final failure?) throw failure;
    if (slow.contains(name)) throw TimeoutException('slow');
    if (name == 'bots') return {'bots': <Object?>[], 'revision': 1};
    if (name == 'rooms') await slowRooms?.future;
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

  Future<void> start(WidgetTester tester, {bool remote = false}) async {
    host = _Host();
    host.answers['rooms'] = _rooms('I look');
    host.answers['roomMessages'] = _page([_message(1, 'Hi', author: 'user')]);
    rooms = ManagementRoomsController(
      remote
          ? ManagementAgentClient.mobile(host.request)
          : ManagementAgentClient(host.request),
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

  testWidgets('answers that take too long are asked for again', (tester) async {
    await start(tester);
    host.failure = TimeoutException('slow');
    await changed(tester);
    expect(shown(), ['Hi', 'I look']);
    expect(rooms.error, isNull);

    host.failure = null;
    host.answers['rooms'] = _rooms(null);
    host.answers['roomMessages'] = _page([
      _message(1, 'Hi', author: 'user'),
      _message(2, 'I look'),
    ]);
    // Nothing is announced: it looks again by itself.
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    await tester.pump();
    expect(shown(), ['Hi', 'I look']);
    expect(rooms.live, isEmpty);
    expect(rooms.error, isNull);
  });

  testWidgets('answers that keep taking too long are told', (tester) async {
    await start(tester);
    host.slow = {'roomMessages'};
    var told = 0;
    rooms.addListener(() => told++);
    await changed(tester);
    expect(rooms.stillTrying, isFalse);
    // The rooms are answered each time, which does not start it over.
    for (final seconds in [2, 5]) {
      expect(rooms.stillTrying, isFalse);
      await tester.pump(Duration(seconds: seconds));
      await tester.pump();
      await tester.pump();
    }
    expect(rooms.stillTrying, isTrue);
    expect(shown(), ['Hi', 'I look']);
    expect(rooms.error, isNull);

    // It goes away with the next answer, also when nothing is new.
    host.slow = const {};
    told = 0;
    await tester.pump(const Duration(seconds: 10));
    await tester.pump();
    await tester.pump();
    expect(rooms.stillTrying, isFalse);
    expect(told, greaterThan(0));
    expect(shown(), ['Hi', 'I look']);
  });

  testWidgets('a lost connection is reported and keeps what is shown', (
    tester,
  ) async {
    await start(tester);
    host.failure = StateError('Connection lost.');
    await changed(tester);
    expect(shown(), ['Hi', 'I look']);
    expect(rooms.error, contains('could not be loaded'));
  });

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

  testWidgets('a remote app reads a small page, and all of it only once', (
    tester,
  ) async {
    List<Map<String, Object?>> pages() => [
      for (final (name, payload) in host.asked)
        if (name == 'roomMessages') payload,
    ];
    host = _Host()..slowRooms = Completer();
    host.answers['rooms'] = _rooms(null);
    host.answers['roomMessages'] = _page([
      _message(1, 'Hi', author: 'user'),
    ], version: 'one');
    rooms = ManagementRoomsController(
      ManagementAgentClient.mobile(host.request),
      host.changes.stream,
    );
    addTearDown(rooms.dispose);
    rooms.open('');
    await tester.pump();
    // Whether the Host can send only changes is not known yet.
    expect(pages(), isEmpty);

    host.slowRooms!.complete();
    await tester.pump();
    await tester.pump();
    expect(pages(), [
      {'limit': managementRemoteRoomPage, 'have': ''},
    ]);
    expect(rooms.messages.single.text, 'Hi');

    // What a sent message changes does not bring the whole page again.
    host.answers['roomMessages'] = {
      'version': 'two',
      'base': 'one',
      'change': {
        'keys': {
          'messages': {
            'items': [_message(2, 'Sent', author: 'user')],
            'order': ['m1', 'm2'],
          },
        },
      },
    };
    host.asked.clear();
    await changed(tester);
    expect(pages(), [
      {'limit': managementRemoteRoomPage, 'have': 'one'},
    ]);
    expect(rooms.messages.map((message) => message.text), ['Hi', 'Sent']);
  });

  testWidgets('a remote app reads messages also when the rooms fail', (
    tester,
  ) async {
    await start(tester, remote: true);
    host.answers.remove('rooms');
    rooms.client = ManagementAgentClient.mobile(host.request);
    host.asked.clear();
    await changed(tester);
    expect(host.asked.where((asked) => asked.$1 == 'roomMessages').single.$2, {
      'limit': managementRemoteRoomPage,
    });
    expect(rooms.messages.single.text, 'Hi');
  });

  testWidgets('the desktop leaves the size of a page to the Host', (
    tester,
  ) async {
    await start(tester);
    expect(host.asked.where((asked) => asked.$2.containsKey('limit')), isEmpty);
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
