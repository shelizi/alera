import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show Host, chat, close, id, wait;
import 'management_rooms_test.dart' show Rooms;

/// How often the panel was built while [during] ran.
Future<int> _builds(Future<void> Function() during) async {
  var builds = 0;
  debugOnRebuildDirtyWidget = (element, _) {
    if (element.widget is ManagementAgentPanel) builds++;
  };
  try {
    await during();
  } finally {
    debugOnRebuildDirtyWidget = null;
  }
  return builds;
}

int _asked(Host host) =>
    host.requests.where((request) => request.$1 == 'sessionStatus').length;

void main() {
  for (final phone in [false, true]) {
    final where = phone ? 'a phone' : 'a computer';
    testWidgets('on $where the chat is not built again without news', (
      tester,
    ) async {
      final host = Host()..say('All green.');
      await tester.pumpWidget(chat(host, phone: phone));
      await wait(tester, 1500);
      expect(find.text('All green.'), findsOneWidget);
      final asked = _asked(host);
      // Long enough for the list, saved history, and ready polls (1.8 s each).
      expect(await _builds(() => wait(tester, 7000)), 0);
      expect(_asked(host), inInclusiveRange(asked + 3, asked + 5));

      // Appending to the tail message updates only that row, not the panel.
      expect(
        await _builds(() async {
          host.say(' And released.');
          await wait(tester, 2500);
        }),
        0,
      );
      expect(find.text('All green. And released.'), findsOneWidget);
      await close(tester);
    });

    testWidgets('on $where a running turn without news is not built again', (
      tester,
    ) async {
      final host = Host()
        ..phase = 'running'
        ..turn = 'turn'
        ..elapsed = 1000
        ..call('cargo build', 'in_progress');
      await tester.pumpWidget(chat(host, phone: phone));
      await wait(tester, 1500);
      expect(find.text('cargo build'), findsOneWidget);
      final asked = _asked(host);
      expect(
        await _builds(() async {
          for (var i = 0; i < 20; i++) {
            host.elapsed = host.elapsed! + 100;
            await wait(tester, 100);
          }
        }),
        0,
      );
      expect(_asked(host), greaterThan(asked + 2));
      host.end();
      await wait(tester, 1000);
      expect(find.byTooltip('Cancel turn'), findsNothing);
      await close(tester);
    });
  }

  testWidgets('a status that changed is shown, also after a lost connection', (
    tester,
  ) async {
    final host = Host();
    await tester.pumpWidget(chat(host));
    await wait(tester, 1500);
    host.answers['sessionStatus'] = (_) => throw StateError('offline');
    await wait(tester, 3000);
    final lost = find.textContaining('Cached history is read-only');
    expect(lost, findsOneWidget);
    host.answers.clear();
    await wait(tester, 3000);
    expect(lost, findsNothing);
    host
      ..phase = 'running'
      ..turn = 'turn'
      ..elapsed = 0;
    await wait(tester, 2000);
    expect(find.byTooltip('Cancel turn'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a quiet group chat still shows new links and a missing lead', (
    tester,
  ) async {
    final rooms = Rooms()..say('See main.dart.', id: 'report');
    rooms.host
      ..memory.selectedRoom = ''
      ..answers['ensureRoomLead'] = (_) => {'lead': null};
    rooms.extra = {
      'features': ['ensureLead', 'recheckLead'],
    };
    await tester.pumpWidget(rooms.panel());
    await wait(tester, 5000);
    expect(find.textContaining('main.dart'), findsOneWidget);
    expect(find.text('Check Again'), findsOneWidget);
    expect(find.textContaining('was not found'), findsNothing);

    Map<String, Object?> file(String shown) => {
      'name': 'main.dart',
      'image': false,
      'path': '/work/$shown',
      'ref': shown,
      'shown': shown,
      'project': 'Alera',
      'worktree': 'main',
    };
    rooms.messages.single['fileLinks'] = [
      {
        'text': 'main.dart',
        'near': true,
        'more': false,
        'files': [file('lib/main.dart'), file('test/main.dart')],
      },
    ];
    rooms.extra = {
      ...rooms.extra,
      'leadMissing': {
        'looking': false,
        'problems': [
          {'provider': 'claude', 'problem': 'missing', 'program': 'claude'},
        ],
      },
    };
    rooms.changes.add(null);
    await wait(tester);
    expect(find.textContaining('Claude Code was not found'), findsOneWidget);
    await tester.tapOnText(find.textRange.ofSubstring('main.dart'));
    await wait(tester);
    expect(find.text('test/main.dart'), findsOneWidget);
    await close(tester);
  });

  test('only what the chat shows counts as news', () {
    Map<String, Object?> view(Object? elapsed, {String phase = 'running'}) => {
      'record': {'id': id, 'revision': 1},
      'live': {'phase': phase, 'turnElapsedMs': elapsed},
      'receipts': [
        {'status': 'applied'},
      ],
    };
    expect(managementSameStatus(view(1), view(900)), isTrue);
    expect(managementSameStatus(view(null), view(900)), isFalse);
    expect(
      managementSameStatus(
        {
          ...view(1),
          'live': {
            'phase': 'running',
            'turnElapsedMs': 1,
            'latestCursor': 1,
            'historySavedThroughCursor': 0,
          },
        },
        {
          ...view(1),
          'live': {
            'phase': 'running',
            'turnElapsedMs': 1,
            'latestCursor': 9,
            'historySavedThroughCursor': 5,
          },
        },
      ),
      isTrue,
    );
    expect(managementSameStatus(view(1), view(1, phase: 'ready')), isFalse);
    expect(managementSameAnswer([1, null], [1]), isFalse);
    expect(managementSameAnswer({'a': null}, {'b': null}), isFalse);
    expect(managementSameAnswer(view(1), view(2)), isFalse);
  });
}
