import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_transcript_rows.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const bot = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const worker = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';

/// A Bot with one worker.
class Workers {
  Workers(this.host) {
    host.answers['bots'] = (_) => {
      'revision': 1,
      'bots': [
        {
          'id': bot,
          'name': 'Builder',
          'purpose': '',
          'avatar': 'robot',
          'pinned': false,
          'archived': false,
          'homeSessionId': id,
          'sessionIds': [id],
        },
      ],
      'schedules': <Object?>[],
    };
    host.answers['botWork'] = (_) => work;
    host.answers['stopAssignment'] = (_) {
      state = 'stopped';
      return work;
    };
    host.answers['setBotWorkPaused'] = (_) {
      paused = null;
      return work;
    };
  }
  final Host host;
  String state = 'running';
  String? report;
  String? paused;
  final changes = StreamController<String?>.broadcast();
  final opened = <String>[];

  ManagementJson get work => {
    'botId': bot,
    'dispatch': {'pausedReason': paused},
    'waitingNotices': <Object?>[],
    'assignments': [
      {
        'id': worker,
        'chatId': id,
        'title': 'Fix the build',
        'state': state,
        'projectId': 'project',
        'workspaceId': 'workspace',
        'workspaceInstanceId': 'instance',
        'workspaceName': 'main',
        'profileName': 'Codex',
        'tabId': 'tab',
        'report': report,
        if (state == 'accepted') ...{
          'acceptedBy': 'bot',
          'acceptedEvidence': 'Ran all tests.',
        },
      },
    ],
  };

  ManagementChatPlatform get platform => ManagementChatPlatform(
    workChanges: changes.stream,
    openWorker: (item) async {
      opened.add(item.tabId!);
      return true;
    },
  );

  /// The Bot starts the worker in a turn of its own.
  void start() => host
    ..events.add({'kind': 'userPrompt', 'text': 'Fix it'})
    ..call('alera.propose_worker', 'completed')
    ..events.add({
      'kind': 'managementActionResult',
      'actionId': worker,
      'status': 'applied',
    })
    ..say('Started a worker.')
    ..end();
}

void main() {
  test('a worker has one row below the answer and no line of its own', () {
    ManagementMessage said(String kind, String key, {String? action}) =>
        ManagementMessage(kind, key, key: key, actionId: action);
    final messages = [
      said('notice', 'g:1'),
      said('status', 'g:2', action: worker),
      said('status', 'g:3', action: 'other'),
      said('assistant', 'g:4'),
      const ManagementMessage('status', '', key: 'g:5', turnEnd: 'end_turn'),
    ];
    List<String> shape({Set<String> workers = const {}, bool open = false}) => [
      for (final row in managementTranscriptRows(
        messages,
        workers: workers,
        openTurns: {if (open) 'turn-g:5'},
      ))
        '${row.kind.name} ${row.start}-${row.end}',
    ];
    expect(shape(), [
      'message 0-1',
      'message 1-2',
      'message 2-3',
      'message 3-4',
    ]);
    expect(shape(workers: {worker}), [
      'message 0-1',
      'message 2-3',
      'message 3-4',
      'workers 1-4',
    ]);
    // A turn that still runs shows its worker at the end.
    final live = managementTranscriptRows(
      messages.sublist(0, 2),
      workers: {worker},
      live: true,
    );
    expect(live.last.kind, ManagementRowKind.workers);
  });

  test('a state of a newer Host is not taken for a finished one', () {
    final item = ManagementAssignment.fromJson({'id': worker, 'state': 'x'})!;
    expect(item.state, ManagementAssignmentState.unknown);
    expect(item.state.active, isFalse);
  });

  testWidgets('a worker card follows its worker in place', (tester) async {
    final host = Host();
    final workers = Workers(host)..start();
    await tester.pumpWidget(chat(host, platform: workers.platform));
    await wait(tester);
    expect(find.text('Fix the build'), findsOneWidget);
    expect(find.text('Codex · main'), findsOneWidget);
    expect(find.text('Working'), findsOneWidget);
    await tester.tap(find.text('Open Agent'));
    await wait(tester, 100);
    expect(workers.opened, ['tab']);

    // A change of another Bot asks nothing.
    int reads() => host.requests.where((r) => r.$1 == 'botWork').length;
    final before = reads();
    workers.changes.add('another');
    await wait(tester, 200);
    expect(reads(), before);

    workers
      ..state = 'reported'
      ..report = 'All tests pass.'
      ..changes.add(bot);
    host.events.add({
      'kind': 'userPrompt',
      'text': 'Alera: the worker reported.',
      'origin': 'wake',
    });
    host
      ..say('The worker is done.')
      ..end();
    await wait(tester);
    expect(find.text('Fix the build'), findsOneWidget);
    expect(find.text('All tests pass.'), findsOneWidget);
    expect(find.text('Stop'), findsNothing);
    // The notice is an event and not something the person wrote.
    expect(find.text('Alera: the worker reported.'), findsNothing);
    await tester.tap(find.text('Alera reported about workers'));
    await wait(tester, 100);
    expect(find.text('Alera: the worker reported.'), findsOneWidget);

    await tester.tap(find.text('Reply'));
    await wait(tester, 100);
    expect(draft(tester), 'About "Fix the build": ');
    // The Bot checks it, and the user has nothing to press.
    expect(find.text('Waiting for the Lead to Check'), findsOneWidget);
    expect(find.text('Mark as Done'), findsNothing);
    workers
      ..state = 'accepted'
      ..changes.add(bot);
    await wait(tester);
    expect(find.text('Accepted by the Lead'), findsOneWidget);
    expect(find.text('What was checked: Ran all tests.'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a pause is explained and can be ended', (tester) async {
    final host = Host();
    final workers = Workers(host)
      ..paused = 'failures'
      ..start();
    await tester.pumpWidget(chat(host, platform: workers.platform));
    await wait(tester);
    await tester.tap(find.text('Resume'));
    await wait(tester, 100);
    expect(host.requests.last.$1, isNot('botWork'));
    expect(find.text('Resume'), findsNothing);
    await close(tester);
  });

  testWidgets('an older Host and a phone show no worker cards', (tester) async {
    final old = Host();
    Workers(old).start();
    final platform = Workers(Host()).platform;
    old.answers['botWork'] = (_) => throw StateError(
      'Unknown management agent request: managementAgent.botWork',
    );
    await tester.pumpWidget(chat(old, platform: platform));
    await wait(tester);
    expect(find.text('Fix the build'), findsNothing);
    expect(find.text('Started a worker.'), findsOneWidget);
    await close(tester);

    final phone = Host();
    Workers(phone).start();
    await tester.pumpWidget(chat(phone, phone: true));
    await wait(tester);
    expect(find.text('Fix the build'), findsNothing);
    expect(phone.requests.any((r) => r.$1 == 'botWork'), isFalse);
    await close(tester);
  });
}
