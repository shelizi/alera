import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_host_reason.dart';
import 'package:alera_management_ui/src/management_remote_draft.dart';
import 'package:alera_management_ui/src/management_suggestions.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _website = 'peer:studio-id:website';

/// This computer and maybe another one, which can take work.
class _Hosts {
  _Hosts({bool other = true, bool phone = false}) {
    rooms
      ..settings = false
      ..unread = 0
      ..extra = {
        'features': ['attachments', 'board', 'stopWork'],
        if (other)
          'peers': [
            {'runtimeId': 'studio-id', 'name': 'Studio'},
          ],
      };
    final answers = rooms.host.answers;
    answers['roomMessages'] = (request) => {
      'messages': rooms.messages,
      'hasMore': false,
      'chats': <Object?>[],
      'assignments': work,
    };
    answers['roomBoard'] = (_) => {'assignments': work};
    answers['remoteProjects'] = (request) {
      asked.add(request);
      return {
        'hosts': hostsListed ?? [studio],
      };
    };
    answers['startRemoteRoomWorker'] = (request) {
      sent.add(request);
      if (refusal case final reason?) throw StateError(reason);
      final id = request['messageId'] as String;
      final known = rooms.messages.any((message) => message['id'] == id);
      // The Host begins a message once. A lost answer is the same message.
      if (!known) {
        begun.add(id);
        rooms.say(
          request['text'] as String,
          id: id,
          project: _website,
          more: {
            'author': 'user',
            'authorName': 'You',
            'delivery': 'sending',
            if (request['attachments'] != null)
              'attachments': [
                for (final item in request['attachments'] as List<Object?>)
                  if (item is Map)
                    {
                      'name': (item['path'] as String? ?? 'file')
                          .split(RegExp(r'[\\/]'))
                          .last,
                      'path': item['path'],
                      'image': false,
                    },
              ],
          },
        );
      }
      if (loseAnswer) {
        loseAnswer = false;
        throw StateError('The answer did not come back.');
      }
      return {
        'message': rooms.messages.lastWhere((message) => message['id'] == id),
      };
    };
    answers['stopAssignment'] = (request) {
      _refuseTaken(request);
      stopped.add(request);
      return const <String, Object?>{};
    };
    answers['acceptAssignment'] = (request) {
      _refuseTaken(request);
      accepted.add(request);
      return const <String, Object?>{};
    };
    answers['postRoomMessage'] = (request) {
      // Only work on the other computer was taken over.
      if (request['projectId'] == _website) _refuseTaken(request);
      posted.add(request);
      return const <String, Object?>{};
    };
    answers['retryRoomMessage'] = (request) {
      retries.add(request);
      _refuseTaken(request);
      return const <String, Object?>{};
    };
    for (final method in const [
      'takeBackRemoteWork',
      'takeOverPeerWork',
      'handBackPeerWork',
      'askLeadForPeerWork',
    ]) {
      answers[method] = (request) async {
        ordered.add((method, request));
        await answering?.future;
        return const <String, Object?>{};
      };
    }
    answers['checkRemoteWork'] = (request) {
      checked.add(request);
      return const <String, Object?>{};
    };
    Future<ManagementJson> request(
      String method,
      ManagementJson payload,
      Duration _,
    ) async => await answers[method.split('.').last]?.call(payload) ?? const {};
    client = phone
        ? ManagementAgentClient.mobile(request)
        : ManagementAgentClient(request);
  }

  final rooms = Rooms();
  final asked = <ManagementJson>[];
  final sent = <ManagementJson>[];
  final begun = <String>[];
  final stopped = <ManagementJson>[];
  final checked = <ManagementJson>[];
  final accepted = <ManagementJson>[];
  final posted = <ManagementJson>[];
  final retries = <ManagementJson>[];
  final ordered = <(String, ManagementJson)>[];

  /// Holds back the answer to an order.
  Completer<void>? answering;

  /// Someone on the other computer is in charge.
  bool taken = false;

  void _refuseTaken(ManagementJson request) {
    if (taken && request['confirmed'] != true) throw _TakenOver();
  }

  /// A task nobody confirmed, and its work with the same ID.
  void unsure([ManagementJson more = const {}]) {
    work = [
      job('uncertain', {'arrived': false, ...more}),
    ];
    rooms.say(
      'Fix the header',
      id: 'job',
      project: _website,
      more: {
        'author': 'user',
        'authorName': 'You',
        'delivery': 'uncertain',
        'problem': 'The other computer is not connected.',
      },
    );
  }

  String? refusal;

  /// Set when the Host stored the message and the answer never arrived.
  bool loseAnswer = false;

  /// Replaces the computer list. Null keeps [studio].
  List<ManagementJson>? hostsListed;
  List<ManagementJson> work = [];
  late final ManagementAgentClient client;
  late final controller = ManagementRoomsController(
    client,
    rooms.changes.stream,
  )..open('');

  ManagementJson studio = {
    'runtimeId': 'studio-id',
    'name': 'Studio',
    'state': 'ready',
    'problem': null,
    'projects': [
      {
        'id': 'website',
        'name': 'Website',
        'worktrees': [
          {'id': 'tree', 'name': 'main'},
        ],
      },
    ],
    'profiles': [
      {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
      {'id': 'codex', 'name': 'Codex', 'agentType': 'codex'},
    ],
  };

  ManagementJson job(String state, [ManagementJson more = const {}]) => {
    'id': 'job',
    'botId': 'user',
    'title': 'Studio / Fix the header',
    'state': state,
    'projectId': _website,
    'workspaceId': '',
    'workspaceName': 'main',
    'profileName': 'Claude',
    'agentType': 'claude',
    'canBeTold': false,
    'updatedAt': '2026-12-25T10:00:00Z',
    'remote': {
      'runtimeId': 'studio-id',
      'hostName': 'Studio',
      'projectName': 'Website',
      'title': 'Fix the header',
      'contact': null,
      'stopping': false,
      'stopProblem': null,
      ...more,
    },
  };

  void event(String state, String text) => rooms.say(
    text,
    project: _website,
    more: {
      'author': 'worker',
      'authorId': 'job',
      'authorName': 'Claude',
      'event': state,
      'assignmentId': 'job',
    },
  );

  Future<void> show(
    WidgetTester tester, {
    bool touch = false,
    double? width,
    bool otherComputers = true,
    Future<List<ManagementAttachment>> Function()? pickFiles,
  }) async {
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: width ?? (touch ? 400 : 760),
            height: 560,
            child: ManagementRoomView(
              controller: controller,
              memory: rooms.host.memory,
              touch: touch,
              canDecide: !touch,
              otherComputers: otherComputers,
              pickFiles: pickFiles,
            ),
          ),
        ),
      ),
    );
    await settle(tester);
  }
}

class _TakenOver implements ManagementCodedFailure {
  @override
  String get code => 'taken_over';

  @override
  String get message =>
      'This work was taken over on Studio. Confirm to go on anyway.';
}

class _Refused implements ManagementCodedFailure {
  const _Refused(this.message);

  @override
  String get code => 'refused';

  @override
  final String message;
}

final _problem = find.byKey(const Key('management-remote-problem'));
final _send = find.byKey(const Key('management-room-send'));

Future<void> _enterKey(WidgetTester tester) async {
  await tester.sendKeyEvent(LogicalKeyboardKey.enter);
  await settle(tester);
}

ManagementJson _readyStudio() => {
  'runtimeId': 'studio-id',
  'name': 'Studio',
  'state': 'ready',
  'problem': null,
  'projects': [
    {
      'id': 'website',
      'name': 'Website',
      'worktrees': [
        {'id': 'tree', 'name': 'main'},
      ],
    },
  ],
  'profiles': [
    {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
  ],
};

/// One Agent, so choosing the project is enough to send.
Future<_Hosts> _chooseWebsite(WidgetTester tester) async {
  final hosts = _Hosts()..studio = _readyStudio();
  await hosts.show(tester);
  await tester.enterText(input, 'Fix the header #website');
  await settle(tester);
  await _enterKey(tester);
  expect(find.text('# Studio / Website'), findsOneWidget);
  expect(find.text('New: Claude'), findsOneWidget);
  expect(hosts.sent, isEmpty);
  return hosts;
}

/// The view asks again while a computer is chosen.
Future<void> _refreshChoice(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 10));
  await settle(tester);
}

Future<void> _doesNotSend(WidgetTester tester, _Hosts hosts) async {
  await _enterKey(tester);
  await tester.tap(_send, warnIfMissed: false);
  await settle(tester);
  expect(hosts.sent, isEmpty);
  expect(
    tester.widget<TextField>(input).controller!.text.trim(),
    'Fix the header',
  );
}

void main() {
  test('the name of a computer and of a project find it together', () {
    bool finds(String query) =>
        managementMatchesRemote(query, 'Mac Studio', 'Website');
    expect(['', 'web', 'studio', 'mac studio web'].every(finds), isTrue);
    expect(['studio/', 'studio/web', 'mac / site'].every(finds), isTrue);
    expect(['studio/app', 'laptop web', 'studio app'].any(finds), isFalse);
  });

  test('a space belongs to the name only after that of a computer', () {
    String? query(String text, [List<String> hosts = const ['Studio']]) =>
        managementHostProjectCompletion(
          TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(offset: text.length),
          ),
          hosts,
        )?.query;
    expect(query('Fix #studio web'), 'studio web');
    expect(query('Fix #web'), 'web');
    expect(query('Fix #app and more'), isNull);
    expect(query('# Studio web'), isNull);
    expect(query('Fix #studio web', const []), isNull);
  });

  test('a computer says that it allows more projects than it lists', () {
    const own = {'runtimeId': 'studio', 'name': 'Studio', 'state': 'allowed'};
    expect(ManagementRemoteHost.fromJson(own).moreProjects, isFalse);
    final full = ManagementRemoteHost.fromJson({...own, 'moreProjects': true});
    expect(full.moreProjects, isTrue);
  });

  test('work on another computer never waits for this user', () {
    ManagementAssignment read(String state) =>
        ManagementAssignment.fromJson(_Hosts().job(state))!;
    expect(read('reported').waitsForUser, isFalse);
    expect(read('reported').title, 'Fix the header');
    expect(read('reviewing').state, ManagementAssignmentState.unknown);
    expect(read('reviewing').stateName, 'reviewing');
  });

  testWidgets('with one computer nothing is new and nobody is asked', (
    tester,
  ) async {
    final hosts = _Hosts(other: false);
    await hosts.show(tester);
    await tester.enterText(input, 'Fix #');
    await settle(tester);
    expect(find.text('APP'), findsOneWidget);
    expect(find.text('SITE'), findsOneWidget);
    expect(find.text('This Computer'), findsNothing);
    expect(hosts.asked, isEmpty);
    await close(tester);
  });

  testWidgets('a phone names no computer of an older Host', (tester) async {
    final hosts = _Hosts(phone: true, other: false);
    await hosts.show(tester, touch: true);
    await tester.enterText(input, 'Fix #');
    await settle(tester);
    expect(find.text('This Computer'), findsNothing);
    expect(hosts.asked, isEmpty);
    await close(tester);
  });

  for (final width in const [320.0, 390.0]) {
    testWidgets('a phone $width wide starts work on another computer', (
      tester,
    ) async {
      final hosts = _Hosts(phone: true)
        ..studio = {
          ..._readyStudio(),
          'profiles': [
            {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
            {'id': 'codex', 'name': 'Codex', 'agentType': 'codex'},
          ],
        };
      await hosts.show(tester, touch: true, width: width);
      await tester.enterText(input, 'Fix the header #website');
      await settle(tester);
      await tester.tap(find.text('Studio / Website'));
      await settle(tester);
      expect(find.text('# Studio / Website'), findsOneWidget);
      await tester.tap(find.byKey(const Key('management-remote-agent')));
      await tester.pumpAndSettle();
      expect(find.byType(BottomSheet), findsOneWidget);
      // Back closes the panel first and chooses nothing.
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byType(BottomSheet), findsNothing);
      expect(find.text('Choose an Agent'), findsOneWidget);
      await tester.tap(find.byKey(const Key('management-remote-agent')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Codex'));
      await tester.pumpAndSettle();
      expect(find.text('New: Codex'), findsOneWidget);
      expect(tester.getSize(_send).height, greaterThanOrEqualTo(44));
      await tester.tap(_send);
      await settle(tester);
      expect(hosts.sent.single['profileId'], 'codex');
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('a phone takes over work of another computer', (tester) async {
    final hosts = _Hosts(phone: true, other: false);
    hosts.work = [
      {
        ...hosts.rooms.work.single,
        'state': 'running',
        'from': 'Laptop',
        'peerControl': {'owner': 'remoteLead', 'canTakeOver': true},
      },
    ];
    hosts.rooms.say(
      '',
      more: {
        'author': 'worker',
        'authorId': worker,
        'authorName': 'Codex',
        'event': 'running',
        'assignmentId': worker,
        'from': 'Laptop',
      },
    );
    await hosts.show(tester, touch: true);
    expect(find.text('Ask the Lead to Join'), findsWidgets);
    await tester.tap(find.text('Take Over').first);
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-peer-confirm')));
    await settle(tester);
    expect(hosts.ordered.single.$1, 'takeOverPeerWork');
    await close(tester);
  });

  testWidgets('without the right nothing of other computers is offered', (
    tester,
  ) async {
    final hosts = _Hosts(phone: true);
    hosts.work = [
      {
        ...hosts.rooms.work.single,
        'state': 'running',
        'from': 'Laptop',
        'peerControl': {'owner': 'remoteLead', 'canTakeOver': true},
      },
    ];
    hosts.rooms.say(
      '',
      more: {
        'author': 'worker',
        'authorId': worker,
        'authorName': 'Codex',
        'event': 'running',
        'assignmentId': worker,
        'from': 'Laptop',
      },
    );
    await hosts.show(tester, touch: true, otherComputers: false);
    expect(find.text('From Laptop'), findsOneWidget);
    expect(find.text('Take Over'), findsNothing);
    expect(find.text('Ask the Lead to Join'), findsNothing);
    await tester.enterText(input, 'Fix #');
    await settle(tester);
    expect(find.text('This Computer'), findsNothing);
    expect(hosts.asked, isEmpty);
    await close(tester);
  });

  Future<_Hosts> choosing(
    WidgetTester tester, {
    bool supported = true,
    bool phone = false,
    double? width,
    ManagementJson? listed,
  }) async {
    final hosts = _Hosts(phone: phone)
      ..studio = {..._readyStudio(), 'supportsModelChoice': supported};
    hosts.rooms.extra['features'] = [
      'attachments',
      'board',
      'remoteModelChoice',
    ];
    hosts.rooms.host.answers['remoteAgentModels'] = (request) =>
        listed ??
        {
          'choosesModel': true,
          'complete': true,
          'efforts': ['low', 'high'],
          'models': [
            {'id': 'opus', 'name': 'Opus'},
          ],
          'problem': null,
        };
    await hosts.show(tester, touch: phone, width: width);
    await tester.enterText(input, 'Fix the header #website');
    await settle(tester);
    await tester.tap(find.text('Studio / Website'));
    await settle(tester);
    return hosts;
  }

  final pill = find.byKey(const Key('management-worker-pill'));

  testWidgets('a model is chosen for work on another computer', (tester) async {
    final hosts = await choosing(tester);
    expect(find.text('As Set There'), findsOneWidget);
    await tester.tap(pill);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Opus'));
    await tester.pumpAndSettle();
    await tester.tap(_send);
    await settle(tester);
    expect(hosts.sent.single['model'], 'opus');
    await close(tester);
  });

  testWidgets('a computer that takes no choice gets no menu', (tester) async {
    final hosts = await choosing(tester, supported: false);
    expect(pill, findsNothing);
    await tester.tap(_send);
    await settle(tester);
    expect(hosts.sent.single.containsKey('model'), isFalse);
    await close(tester);
  });

  testWidgets('a list that could not be read is explained', (tester) async {
    const problem = 'The other computer did not approve this one yet.';
    final hosts = await choosing(
      tester,
      listed: {
        'models': <Object?>[],
        'efforts': <Object?>[],
        'problem': problem,
      },
    );
    await tester.tap(pill);
    await tester.pumpAndSettle();
    expect(find.text(problem), findsOneWidget);
    await tester.tapAt(const Offset(5, 5));
    await tester.pumpAndSettle();
    await tester.tap(_send);
    await settle(tester);
    expect(hosts.sent.single.containsKey('model'), isFalse);
    await close(tester);
  });

  for (final width in const [320.0, 390.0]) {
    testWidgets('a phone $width wide chooses a model from below', (
      tester,
    ) async {
      await choosing(tester, phone: true, width: width);
      expect(tester.getSize(pill).height, greaterThanOrEqualTo(44));
      await tester.tap(pill);
      await tester.pumpAndSettle();
      expect(find.byType(BottomSheet), findsOneWidget);
      await tester.tap(find.text('Opus'));
      await tester.pumpAndSettle();
      expect(find.byType(BottomSheet), findsNothing);
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('a task another computer did not take is written again', (
    tester,
  ) async {
    final hosts = await choosing(tester);
    await tester.tap(_send);
    await settle(tester);
    final id = hosts.sent.single['messageId'];
    hosts.work = [
      {...hosts.job('failed'), 'id': id},
    ];
    hosts.rooms.messages.last['delivery'] = 'failed';
    hosts.rooms.changes.add(null);
    await settle(tester);
    await tester.tap(find.text('Change and Send Again'));
    await settle(tester);
    expect(find.text('Fix the header'), findsWidgets);
    expect(pill, findsOneWidget);
    await tester.tap(_send);
    await settle(tester);
    expect(hosts.sent, hasLength(2));
    expect(hosts.sent.last['messageId'], isNot(id));
    await close(tester);
  });

  testWidgets('the card names what the work was started with', (tester) async {
    final hosts = _Hosts();
    hosts
      ..work = [
        hosts.job('running', {'model': 'opus', 'effort': 'high'}),
      ]
      ..event('running', '');
    await hosts.show(tester);
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('management-remote-model-job')),
          )
          .data,
      'Model: opus · Thinking Level: High',
    );
    await close(tester);
  });

  testWidgets('a project of another computer gets the task', (tester) async {
    final hosts = _Hosts();
    await hosts.show(tester);
    expect(hosts.asked, isEmpty);
    await tester.enterText(input, 'Fix the header #');
    await settle(tester);
    expect(hosts.asked, [
      {'refresh': true},
    ]);
    expect(find.text('This Computer'), findsNWidgets(2));
    expect(find.text('Studio / Website'), findsOneWidget);
    await tester.enterText(input, 'Fix the header #studio web');
    await settle(tester);
    expect(find.text('APP'), findsNothing);
    await _enterKey(tester);
    expect(find.text('# Studio / Website'), findsOneWidget);
    expect(find.text('main'), findsOneWidget);

    // Two Agents are a decision.
    expect(find.text('Choose an Agent'), findsOneWidget);
    await _enterKey(tester);
    expect(hosts.sent, isEmpty);
    await tester.enterText(input, 'Fix the header @cla');
    await settle(tester);
    expect(find.text('Start a New Agent on Studio'), findsOneWidget);
    await _enterKey(tester);
    expect(find.text('New: Claude'), findsOneWidget);
    await _enterKey(tester);
    final request = hosts.sent.single;
    expect(request.remove('messageId'), isA<String>());
    expect(request, {
      'runtimeId': 'studio-id',
      'projectId': 'website',
      'workspaceId': 'tree',
      'profileId': 'claude',
      'text': 'Fix the header',
    });
    expect(hosts.rooms.posted, isEmpty);
    expect(hosts.rooms.started, isEmpty);
    // The next message goes to nobody else by accident.
    expect(find.text('Choose an Agent'), findsNothing);
    await close(tester);
  });

  testWidgets('a computer that cannot take work says why', (tester) async {
    final hosts = _Hosts();
    hosts.studio = {
      ...hosts.studio,
      'state': 'offline',
      'problem': 'The other computer is not connected.',
    };
    await hosts.show(tester);
    await tester.enterText(input, 'Fix the header #website');
    await settle(tester);
    expect(find.text('Studio / Website'), findsOneWidget);
    expect(find.text('The other computer is not connected.'), findsOneWidget);
    await _enterKey(tester);
    await tester.tap(find.text('Studio / Website'));
    await settle(tester);
    expect(find.text('Choose an Agent'), findsNothing);
    expect(
      tester.widget<TextField>(input).controller!.text,
      'Fix the header #website',
    );
    await close(tester);
  });

  testWidgets('a refusal keeps the words and can be tried again', (
    tester,
  ) async {
    final hosts = _Hosts()
      ..refusal = 'The other computer does not offer this project any more.';
    hosts.studio['profiles'] = [
      {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
    ];
    await hosts.show(tester);
    await tester.enterText(input, 'Fix the header #website');
    await settle(tester);
    await _enterKey(tester);
    await _enterKey(tester);
    expect(find.text(hosts.refusal!), findsOneWidget);
    expect(hosts.controller.messages.single.text, 'Fix the header');
    hosts.refusal = null;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    // The same message, so it never starts twice.
    expect(hosts.sent, hasLength(2));
    expect(hosts.sent.first, hosts.sent.last);
    await close(tester);
  });

  testWidgets('files keep the task here and say why', (tester) async {
    final hosts = _Hosts();
    hosts.studio['profiles'] = [
      {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
    ];
    await hosts.show(
      tester,
      pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
    );
    await tester.enterText(input, 'Fix the header #website');
    await settle(tester);
    await _enterKey(tester);
    expect(_problem, findsNothing);
    await tester.tap(find.byKey(const Key('management-room-attach')));
    await settle(tester);
    expect(
      find.text(
        'The other computer does not support receiving files yet. Update Alera there.',
      ),
      findsOneWidget,
    );
    await tester.tap(_send, warnIfMissed: false);
    await settle(tester);
    expect(hosts.sent, isEmpty);
    expect(tester.widget<TextField>(input).controller!.text, 'Fix the header ');
    await tester.tap(find.byTooltip('Remove Attachment'));
    await settle(tester);
    expect(_problem, findsNothing);
    await tester.tap(_send);
    await settle(tester);
    expect(hosts.sent, hasLength(1));
    await close(tester);
  });

  testWidgets('files send when the other computer supports them', (
    tester,
  ) async {
    final hosts = _Hosts();
    hosts.studio = {
      ...hosts.studio,
      'supportsAttachments': true,
      'profiles': [
        {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
      ],
    };
    await hosts.show(
      tester,
      pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
    );
    await tester.enterText(input, 'Fix the header #website');
    await settle(tester);
    await _enterKey(tester);
    await tester.tap(find.byKey(const Key('management-room-attach')));
    await settle(tester);
    expect(_problem, findsNothing);
    await tester.tap(_send);
    await settle(tester);
    expect(hosts.sent, hasLength(1));
    expect(hosts.sent.single['attachments'], [
      {'path': r'C:\work\plan.md'},
    ]);
    await close(tester);
  });

  testWidgets('file transfer progress and waiting states render clearly', (
    tester,
  ) async {
    final hosts = _Hosts();
    hosts
      ..work = [
        hosts.job('preparing', {
          'files': [
            {
              'fileId': 'f1',
              'name': 'done.png',
              'size': 100,
              'sentBytes': 100,
              'state': 'sent',
            },
            {
              'fileId': 'f2',
              'name': 'patch.diff',
              'size': 200,
              'sentBytes': 100,
              'state': 'sending',
            },
          ],
        }),
      ]
      ..rooms.say(
        'Check this',
        project: _website,
        more: {
          'author': 'user',
          'authorName': 'You',
          'assignmentId': 'job',
          'delivery': 'sending',
          'attachments': [
            {'id': 'f1', 'name': 'old.png', 'image': false, 'deleted': true},
          ],
          'peerFiles': {
            'state': 'waitingFiles',
            'files': [
              {
                'fileId': 'f1',
                'name': 'done.png',
                'size': 100,
                'receivedBytes': 100,
                'state': 'ready',
              },
              {
                'fileId': 'f2',
                'name': 'patch.diff',
                'size': 200,
                'receivedBytes': 100,
                'state': 'receiving',
              },
            ],
          },
        },
      );
    await hosts.show(tester);
    expect(find.textContaining('Sending attachment 2/2 (50%)'), findsOneWidget);
    expect(find.text('Waiting for attachments (1/2)'), findsOneWidget);
    expect(find.text('old.png (File removed)'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a card names its computer and can be stopped', (tester) async {
    final hosts = _Hosts();
    hosts
      ..work = [hosts.job('running')]
      ..event('running', '');
    await hosts.show(tester);
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('Reply'), findsNothing);
    await tester.tap(find.text('Open On Studio').first);
    await settle(tester);
    expect(find.text('This Work Is on Studio'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await settle(tester);
    await tester.tap(find.text('Stop').first);
    await settle(tester);
    expect(find.text('Stop Work on Studio?'), findsOneWidget);
    expect(hosts.stopped, isEmpty);
    await tester.tap(find.byKey(const Key('management-peer-confirm')));
    await settle(tester);
    expect(hosts.stopped, [
      {'assignmentId': 'job'},
    ]);

    // Nobody knows how it stands now, so it only says how it stood.
    const away = 'The other computer is not connected.';
    hosts.work = [
      hosts.job('running', {'contact': away, 'stopping': true}),
    ];
    hosts.rooms.changes.add(null);
    await settle(tester);
    expect(find.textContaining(away), findsOneWidget);
    expect(find.textContaining('This is how it stood at'), findsOneWidget);
    expect(find.textContaining('Stopping…'), findsOneWidget);
    expect(find.text('Stop'), findsNothing);
    await close(tester);
  });

  testWidgets('an unknown result can be asked for but not sent again', (
    tester,
  ) async {
    const away = 'The other computer is not connected.';
    final hosts = _Hosts()..unsure({'contact': away, 'canCheck': true});
    await hosts.show(tester);
    expect(find.textContaining('not known whether it arrived'), findsOneWidget);
    expect(find.textContaining('once Studio says'), findsOneWidget);
    expect(find.textContaining(away), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    await tester.tap(find.text('Check Again').first);
    await settle(tester);
    expect(hosts.checked, [
      {'assignmentId': 'job'},
    ]);
    expect(hosts.sent, isEmpty);
    await close(tester);
  });

  testWidgets('work of another key says where to look', (tester) async {
    const other = 'This work began before the other computer got a new key';
    final hosts = _Hosts()..unsure({'contact': '$other.'});
    await hosts.show(tester);
    expect(find.textContaining(other), findsOneWidget);
    expect(find.text('Asking the Other Computer…'), findsNothing);
    expect(find.textContaining('Alera keeps asking'), findsNothing);
    expect(find.text('Check Again'), findsNothing);
    expect(find.text('Retry'), findsNothing);
    await close(tester);
  });

  testWidgets('a phone does not ask the other computer', (tester) async {
    final hosts = _Hosts(phone: true)..unsure({'canCheck': true});
    await hosts.show(tester, touch: true);
    expect(find.textContaining('not known whether it arrived'), findsOneWidget);
    expect(find.text('Check Again'), findsNothing);
    await close(tester);
  });

  testWidgets('a report is accepted where the work ran', (tester) async {
    final hosts = _Hosts();
    hosts
      ..work = [hosts.job('reported')]
      ..event('reported', 'The header is fixed');
    await hosts.show(tester);
    expect(find.text('Reported'), findsOneWidget);
    expect(find.text('Mark as Done'), findsNothing);
    expect(find.text('Stop'), findsNothing);
    // The work of this computer is the only one to check here.
    expect(hosts.controller.reported.map((work) => work.id), [worker]);
    await close(tester);
  });

  testWidgets('a state of a newer Alera shows as it came', (tester) async {
    final hosts = _Hosts();
    hosts.work = [hosts.job('reviewing')];
    await hosts.show(tester);
    await tester.tap(find.byKey(const Key('management-room-panel-board')));
    await settle(tester);
    expect(find.text('reviewing'), findsOneWidget);
    expect(find.textContaining('does not know this state'), findsOneWidget);
    expect(find.text('Stop'), findsNothing);
    await close(tester);
  });

  testWidgets('a phone stops the work and sends it again', (tester) async {
    final hosts = _Hosts(phone: true);
    hosts
      ..work = [hosts.job('running')]
      ..rooms.say(
        'Fix the footer',
        project: _website,
        more: {'author': 'user', 'authorName': 'You', 'delivery': 'failed'},
      )
      ..event('running', '');
    await hosts.show(tester, touch: true);
    expect(find.text('Fix the footer'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    expect(find.text('Stop'), findsWidgets);
    await close(tester);
  });

  testWidgets('work another computer asked for names it', (tester) async {
    final hosts = _Hosts(other: false);
    hosts.work = [
      {...hosts.rooms.work.single, 'state': 'running', 'from': 'Laptop'},
    ];
    hosts.rooms.say(
      '',
      more: {
        'author': 'worker',
        'authorId': worker,
        'authorName': 'Codex',
        'event': 'running',
        'assignmentId': worker,
        'from': 'Laptop',
      },
    );
    await hosts.show(tester);
    expect(find.text('From Laptop'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a choice is kept when the list changes and is not sent', (
    tester,
  ) async {
    final hosts = await _chooseWebsite(tester);

    hosts.studio = {..._readyStudio(), 'projects': <Object?>[]};
    await _refreshChoice(tester);
    expect(
      find.text('The other computer does not offer this project any more.'),
      findsOneWidget,
    );
    await _doesNotSend(tester, hosts);

    hosts
      ..studio = _readyStudio()
      ..hostsListed = const <ManagementJson>[];
    await _refreshChoice(tester);
    expect(
      find.text('This computer is not connected to the other one any more.'),
      findsOneWidget,
    );
    await _doesNotSend(tester, hosts);

    hosts
      ..hostsListed = null
      ..studio = {
        ..._readyStudio(),
        'state': 'offline',
        'problem': 'The other computer is not connected.',
      };
    await _refreshChoice(tester);
    expect(find.text('The other computer is not connected.'), findsOneWidget);
    await _doesNotSend(tester, hosts);

    hosts.studio = {
      ..._readyStudio(),
      'projects': [
        {'id': 'website', 'name': 'Website', 'worktrees': <Object?>[]},
      ],
    };
    await _refreshChoice(tester);
    expect(_problem, findsNothing);
    expect(find.text('Choose a Worktree'), findsOneWidget);
    expect(find.text('main'), findsNothing);
    await _doesNotSend(tester, hosts);
    await close(tester);
  });

  testWidgets('an answer that does not come back is the same message', (
    tester,
  ) async {
    final hosts = _Hosts()
      ..loseAnswer = true
      ..studio = _readyStudio();
    await hosts.show(tester);
    await tester.enterText(input, 'Fix the header #website');
    await settle(tester);
    await _enterKey(tester);
    await tester.tap(_send);
    await settle(tester);
    expect(find.text('The answer did not come back.'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    expect(hosts.begun, hasLength(1));
    expect(hosts.sent, hasLength(1));

    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(hosts.sent, hasLength(2));
    expect(hosts.sent.first['messageId'], hosts.sent.last['messageId']);
    expect(hosts.begun, <String>[hosts.sent.first['messageId'] as String]);
    expect([
      for (final message in hosts.controller.messages)
        if (message.text == 'Fix the header') message.id,
    ], hosts.begun);
    expect(find.text('Retry'), findsNothing);
    await close(tester);
  });

  testWidgets('only the computer that sent work sends it again', (
    tester,
  ) async {
    final hosts = _Hosts(other: false);
    for (final (text, from) in [('Mine', null), ('Theirs', 'Laptop')]) {
      hosts.rooms.say(
        text,
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'failed',
          'from': ?from,
        },
      );
    }
    await hosts.show(tester);
    expect(find.text('Theirs'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    await close(tester);
  });

  testWidgets('taken over work is asked about before an order goes out', (
    tester,
  ) async {
    final hosts = _Hosts()..taken = true;
    hosts
      ..work = [
        hosts.job('reported', {
          'owner': 'hostUser',
          'takenOver': true,
          'canAccept': true,
          'canTakeBack': true,
        }),
      ]
      ..event('reported', 'The header is fixed');
    await hosts.show(tester);
    expect(find.text('Taken over on Studio by its user.'), findsOneWidget);
    await tester.tap(find.text('Accept Work'));
    await settle(tester);
    expect(find.text('Taken Over On Another Computer'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-peer-cancel')));
    await settle(tester);
    expect(hosts.accepted, isEmpty);
    await tester.tap(find.text('Accept Work'));
    await settle(tester);
    await tester.tap(find.text('Accept Anyway'));
    await settle(tester);
    expect(hosts.accepted.single['confirmed'], true);
    await tester.tap(find.text('Take Back'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-peer-confirm')));
    await settle(tester);
    expect(hosts.ordered.single.$1, 'takeBackRemoteWork');
    await close(tester);
  });

  testWidgets('a phone accepts and takes back what a lead gave out', (
    tester,
  ) async {
    final hosts = _Hosts(phone: true);
    hosts
      ..work = [
        hosts.job('reported', {
          'owner': 'remoteLead',
          'leadBotId': bot,
          'canAccept': true,
          'canTakeBack': true,
        }),
      ]
      ..event('reported', 'The header is fixed');
    await hosts.show(tester, touch: true);
    expect(find.text('Accept Work'), findsOneWidget);
    expect(find.text('Take Back'), findsOneWidget);
    expect(find.text('Take Over'), findsNothing);
    await close(tester);
  });

  for (final author in const ['user', 'bot']) {
    testWidgets('sending a $author message again over there', (tester) async {
      final hosts = _Hosts(phone: true)..taken = true;
      hosts
        ..work = [
          {
            ...hosts.job('running', {'owner': 'hostUser', 'takenOver': true}),
            'canBeTold': true,
          },
        ]
        ..rooms.say(
          'Also the footer',
          id: 'more',
          project: _website,
          more: {
            'author': author,
            'authorName': author == 'user' ? 'You' : 'Scout',
            'delivery': 'failed',
            'target': {'kind': 'assignment', 'id': 'job', 'name': 'Claude'},
          },
        );
      await hosts.show(tester, touch: true);
      await tester.tap(find.text('Retry'));
      await settle(tester);
      if (author == 'bot') {
        // A confirmation would be refused too, so none is offered.
        expect(find.text('Retry Anyway'), findsNothing);
        expect(find.textContaining('The lead wrote this message'), findsOne);
        expect(hosts.retries, hasLength(1));
      } else {
        expect(hosts.retries.single.containsKey('confirmed'), isFalse);
        await tester.tap(find.text('Retry Anyway'));
        await settle(tester);
        expect(hosts.retries.last['confirmed'], true);
      }
      await close(tester);
    });
  }

  testWidgets('files of a later message stay with that message', (
    tester,
  ) async {
    final hosts = _Hosts();
    Map<String, Object?> file(String message, String id) => {
      'messageId': message,
      'fileId': id,
      'name': '$id.png',
      'size': 10,
      'sentBytes': 0,
      'state': 'failed',
      'problem': null,
    };
    hosts
      ..work = [
        hosts.job('running', {
          'files': [file('job', 'first'), file('more', 'second')],
        }),
      ]
      ..rooms.say(
        'Also this picture',
        id: 'more',
        project: _website,
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'failed',
          'target': {'kind': 'assignment', 'id': 'job', 'name': 'Claude'},
        },
      )
      ..event('running', '');
    await hosts.show(tester);
    Finder state(String id) =>
        find.byKey(ValueKey('management-remote-state-$id'));
    expect(tester.widget<Text>(state('job')).data, contains('first.png'));
    expect(
      tester.widget<Text>(state('job')).data,
      isNot(contains('second.png')),
    );
    expect(tester.widget<Text>(state('more')).data, contains('second.png'));
    expect(
      tester.widget<Text>(state('more')).data,
      isNot(contains('first.png')),
    );
    await close(tester);
  });

  testWidgets('why a file of a later message failed is said once', (
    tester,
  ) async {
    const problem = 'notes.txt is no longer there.';
    final hosts = _Hosts();
    hosts
      ..work = [
        hosts.job('running', {
          'files': [
            {
              'messageId': 'more',
              'fileId': 'notes',
              'name': 'notes.txt',
              'size': 10,
              'sentBytes': 0,
              'state': 'failed',
              'problem': problem,
            },
          ],
        }),
      ]
      ..rooms.say(
        'Also these notes',
        id: 'more',
        project: _website,
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'failed',
          'problem': problem,
          'target': {'kind': 'assignment', 'id': 'job', 'name': 'Claude'},
        },
      )
      // A newer one reached the same work.
      ..rooms.say(
        'And this',
        project: _website,
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'delivered',
          'target': {'kind': 'assignment', 'id': 'job', 'name': 'Claude'},
        },
      )
      ..event('running', '');
    await hosts.show(tester);
    expect(find.text(problem), findsOneWidget);
    await close(tester);
  });

  test('a refusal with a code is read, but not that of a takeover', () {
    expect(
      managementHostReason(const _Refused('This work has ended.')),
      'This work has ended.',
    );
    expect(managementHostReason(_TakenOver()), isNull);
  });

  testWidgets('an open question holds back only messages of that work', (
    tester,
  ) async {
    final hosts = _Hosts()..taken = true;
    hosts.work = [
      {
        ...hosts.job('running', {'owner': 'hostUser', 'takenOver': true}),
        'canBeTold': true,
      },
    ];
    final asked = Completer<bool>();
    await tester.pumpWidget(const SizedBox());
    final rooms = hosts.controller;
    addTearDown(rooms.dispose);
    await settle(tester);
    rooms.confirmTakenOver = (_, _) => asked.future;
    const there = (bot: false, id: 'job', name: 'Claude');
    rooms.post('First', project: _website, target: there);
    rooms.post('Second', project: _website, target: there);
    rooms.post('Elsewhere', project: 'app');
    await settle(tester);
    expect([for (final post in hosts.posted) post['text']], ['Elsewhere']);
    hosts.taken = false;
    asked.complete(true);
    await settle(tester);
    expect(
      [for (final post in hosts.posted) post['text']],
      ['Elsewhere', 'First', 'Second'],
    );
  });

  testWidgets('taking back shows until the Host has answered', (tester) async {
    final hosts = _Hosts()..answering = Completer<void>();
    hosts
      ..work = [
        hosts.job('running', {'owner': 'hostUser', 'canTakeBack': true}),
      ]
      ..event('running', '');
    await hosts.show(tester);
    await tester.tap(find.text('Take Back'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-peer-confirm')));
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('Taking Back…'), findsOneWidget);
    await tester.tap(find.text('Taking Back…'), warnIfMissed: false);
    await tester.pump(const Duration(milliseconds: 300));
    expect(hosts.ordered, hasLength(1));
    hosts.answering!.complete();
    await settle(tester);
    expect(find.text('Taking Back…'), findsNothing);
    await close(tester);
  });

  testWidgets('a busy order says why and can be given again', (tester) async {
    const busy =
        'The other computer is being asked about this work right now. Try again in a moment.';
    final hosts = _Hosts();
    hosts
      ..work = [
        hosts.job('reported', {'owner': 'remoteUser', 'canAccept': true}),
      ]
      ..event('reported', 'The header is fixed');
    hosts.rooms.host.answers['acceptAssignment'] = (_) =>
        throw const _Refused(busy);
    await hosts.show(tester);
    await tester.tap(find.text('Accept Work'));
    await settle(tester);
    expect(find.text(busy), findsOneWidget);
    expect(find.text('Accept Work'), findsOneWidget);
    await close(tester);
  });

  testWidgets('an order nobody confirmed is not called a failed stop', (
    tester,
  ) async {
    const unsure =
        'Alera closed before it was finished, so it is not certain whether this work will be accepted. Check it and ask again.';
    final hosts = _Hosts();
    hosts
      ..work = [
        hosts.job('reported', {'stopProblem': unsure}),
      ]
      ..event('reported', 'The header is fixed');
    await hosts.show(tester);
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('management-remote-state-job')),
          )
          .data,
      unsure,
    );
    await close(tester);
  });

  testWidgets('an older Host offers nothing about who is in charge', (
    tester,
  ) async {
    final hosts = _Hosts();
    hosts
      ..work = [hosts.job('reported')]
      ..event('reported', 'The header is fixed');
    await hosts.show(tester);
    for (final label in const ['Accept Work', 'Take Back', 'Reply']) {
      expect(find.text(label), findsNothing);
    }
    expect(
      find.byKey(const ValueKey('management-peer-owner-job')),
      findsNothing,
    );
    await close(tester);
  });

  for (final width in const [320.0, 390.0]) {
    testWidgets('work of another computer fits $width', (tester) async {
      tester.view
        ..physicalSize = Size(width, 700)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final hosts = _Hosts(other: false);
      hosts.work = [
        {
          ...hosts.rooms.work.single,
          'state': 'reported',
          'from': 'Laptop',
          'peerControl': {
            'owner': 'remoteLead',
            'canTakeOver': true,
            'canHandBack': false,
          },
        },
      ];
      hosts.rooms.report('The header is fixed');
      await hosts.show(tester);
      expect(find.text('The lead on Laptop is in charge.'), findsOneWidget);
      expect(find.text('Take Over'), findsOneWidget);
      await tester.tap(find.text('Ask the Lead to Join'));
      await settle(tester);
      await tester.tap(find.byKey(const Key('management-peer-confirm')));
      await settle(tester);
      expect(hosts.ordered.single.$1, 'askLeadForPeerWork');
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }
}
