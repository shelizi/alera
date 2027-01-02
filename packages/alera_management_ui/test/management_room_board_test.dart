import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

class _MemoryFilterStore implements AgentTypeFilterStore {
  _MemoryFilterStore([Set<String> initial = const {}])
    : saved = Set<String>.from(initial);
  Set<String> saved;
  @override
  Future<Set<String>> load() async => Set<String>.from(saved);
  @override
  Future<void> save(Set<String> keys) async {
    saved = Set<String>.from(keys);
  }
}

/// One worker in every state, of which the first asks and the second works.
class Board extends Rooms {
  Board({
    List<String> features = const ['board', 'close', 'reopen'],
    this.closes = const {'closed': true},
    this.agentTypes = const {},
  }) {
    extra = {'features': features};
    host.answers['roomBoard'] = (request) {
      boards.add(request);
      if (refuse) throw StateError('gone');
      return {
        'assignments': [
          for (final item in work)
            if (request['projectId'] == null ||
                request['projectId'] == item['projectId'])
              item,
        ],
      };
    };
    host.answers['closeRoomWorker'] = (request) {
      closed.add(request);
      if (refuse) throw StateError('gone');
      final answer = request['confirmed'] == true ? {'closed': true} : closes;
      if (answer['closed'] == true) {
        gone.add(request['assignmentId'] as String);
        changes.add(null);
      }
      return answer;
    };
    host.answers['reopenRoomWorker'] = (request) {
      reopened.add(request);
      gone.remove(request['assignmentId']);
      changes.add(null);
      return {'assignment': work.first};
    };
  }
  final boards = <ManagementJson>[];
  final closed = <ManagementJson>[];
  final reopened = <ManagementJson>[];
  final gone = <String>{};
  ManagementJson closes;
  final Map<String, String> agentTypes;

  @override
  List<ManagementJson> get work => [
    for (final (id, state, activity, project) in [
      ('asks', 'needsInput', 'waiting', 'app'),
      ('works', 'running', 'working', 'app'),
      ('starts', 'preparing', null, 'site'),
      ('told', 'reported', 'done', 'app'),
      ('fine', 'accepted', null, 'app'),
      ('broken', 'failed', null, 'site'),
    ])
      {
        'id': id,
        'title': 'Task $id',
        'state': gone.contains(id) ? 'stopped' : state,
        'projectId': project,
        'workspaceId': project,
        'workspaceName': 'main',
        'profileName': 'Agent $id',
        if (agentTypes.containsKey(id)) 'agentType': agentTypes[id],
        'tabId': gone.contains(id) ? null : 'tab-$id',
        'canBeTold': false,
        'canClose': !gone.contains(id) && id != 'fine' && id != 'broken',
        'canReopen': gone.contains(id),
        'reportedAt': id == 'told' ? '2026-12-25T10:00:00Z' : null,
        'report': id == 'told' ? '**All** `tests` pass' : null,
        'activity': activity == null
            ? null
            : {'state': activity, 'since': '2026-12-25T10:00:00Z'},
      },
  ];
}

final _line = find.byKey(const Key('management-room-working'));
final _list = find.byKey(const Key('management-room-working-list'));
final _open = find.byKey(const Key('management-room-board'));

Finder card(String id) => find.byKey(ValueKey('management-room-card-$id'));
Finder _in(Finder place, String label) =>
    find.descendant(of: place, matching: find.text(label));

/// A spinner never settles.
Future<void> animate(WidgetTester tester) async {
  await settle(tester);
  await tester.pump(const Duration(milliseconds: 400));
  await settle(tester);
}

Future<void> _enter(
  WidgetTester tester,
  Board rooms, {
  double width = 1100,
  bool phone = false,
}) async {
  tester.view.physicalSize = const Size(1200, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(rooms.panel(phone: phone));
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
  await tester.pumpWidget(rooms.panel(width: width, phone: phone));
  await settle(tester);
}

void main() {
  testWidgets('the list closes again, and leaves room for the keyboard', (
    tester,
  ) async {
    final rooms = Board();
    await _enter(tester, rooms, width: 390, phone: true);
    // A phone keeps only the arrow of the button.
    final collapse = find.byWidgetPredicate(
      (widget) => widget is Icon && widget.semanticLabel == 'Collapse',
    );
    expect(collapse, findsNothing);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await animate(tester);
    expect(collapse.hitTestable(), findsOneWidget);
    expect(tester.getSize(_line).height, greaterThanOrEqualTo(40));
    double most() => tester
        .widget<ConstrainedBox>(
          find.ancestor(of: _list, matching: find.byType(ConstrainedBox)).first,
        )
        .constraints
        .maxHeight;
    final high = most();
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await animate(tester);
    expect(most(), lessThan(high));
    await tester.tap(collapse);
    await animate(tester);
    expect(_list, findsNothing);
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('the working list closes an Agent, and asks when it works', (
    tester,
  ) async {
    final rooms = Board(
      closes: {'closed': false, 'working': true, 'changes': 2},
    );
    await _enter(tester, rooms);
    expect(find.textContaining('1 Waiting for You'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    // Who waits comes first.
    expect(
      tester.getTopLeft(_in(_list, 'Agent asks · Task asks')).dy,
      lessThan(tester.getTopLeft(_in(_list, 'Agent works · Task works')).dy),
    );
    await tester.tap(_in(_list, 'Close').last);
    await animate(tester);
    expect(find.text('Close Agent works?'), findsOneWidget);
    expect(find.textContaining('still working'), findsOneWidget);
    expect(find.textContaining('uncommitted changes'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await animate(tester);
    expect(rooms.closed, [
      {'assignmentId': 'works', 'confirmed': false},
    ]);
    await tester.tap(_in(_list, 'Close').last);
    await animate(tester);
    await tester.tap(find.byKey(const Key('management-room-close-confirm')));
    await animate(tester);
    expect(rooms.closed.last, {'assignmentId': 'works', 'confirmed': true});
    await close(tester);
  });

  for (final (changes, says) in [
    (3, 'worktree: 3.'),
    (null, 'Git could not tell'),
    (0, null),
  ]) {
    testWidgets('a closed Agent tells what it left behind: $changes', (
      tester,
    ) async {
      final rooms = Board(closes: {'closed': true, 'changes': changes});
      await _enter(tester, rooms);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);
      await tester.tap(_in(_list, 'Close').last);
      await animate(tester);
      expect(find.byType(AlertDialog), findsNothing);
      const note = Key('management-room-left-behind');
      if (says == null) {
        expect(find.byKey(note), findsNothing);
      } else {
        expect(find.textContaining(says), findsOneWidget);
        await tester.tap(
          find.descendant(
            of: find.byKey(note),
            matching: find.byType(IconButton),
          ),
        );
        await settle(tester);
        expect(find.byKey(note), findsNothing);
      }
      await close(tester);
    });
  }

  testWidgets('each work names its project and worktree', (tester) async {
    final rooms = Board();
    await _enter(tester, rooms);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    Rect of(String text) => tester.getRect(_in(_list, text).first);
    expect(
      of('APP / main').center.dy,
      closeTo(of('Agent asks · Task asks').center.dy, 2),
    );
    await tester.tap(_open);
    await settle(tester);
    expect(_in(card('works'), 'Agent works · APP / main'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a narrow list has the place below the title', (tester) async {
    final rooms = Board();
    await _enter(tester, rooms, width: 390, phone: true);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    final title = tester.getRect(_in(_list, 'Agent asks · Task asks'));
    final place = tester.getRect(_in(_list, 'APP / main').first);
    expect(place.top, greaterThanOrEqualTo(title.bottom - 1));
    expect(place.left, title.left);
    expect(_in(_list, 'Open'), findsNothing);
    await close(tester);
  });

  testWidgets('it says when Git could not tell about changes', (tester) async {
    final rooms = Board(
      closes: {'closed': false, 'working': false, 'changes': 0},
    );
    await _enter(tester, rooms);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(_in(_list, 'Close').last);
    await animate(tester);
    expect(find.textContaining('Git could not tell'), findsOneWidget);
    expect(find.textContaining('still working'), findsNothing);
    expect(find.textContaining('Files with uncommitted'), findsNothing);
    await tester.tap(find.text('Cancel'));
    await animate(tester);
    await close(tester);
  });

  testWidgets('the board sorts all work and follows changes', (tester) async {
    final rooms = Board()..report('Build fixed');
    await _enter(tester, rooms);
    await tester.tap(_open);
    await settle(tester);
    expect(
      find.byKey(const Key('management-room-board-columns')),
      findsOneWidget,
    );
    expect(find.text('Build fixed'), findsNothing);
    final columns = [
      for (final id in ['starts', 'works', 'told', 'fine'])
        tester.getTopLeft(card(id)).dx,
    ];
    expect(columns, [...columns]..sort());
    expect(columns.toSet(), hasLength(4));
    expect(tester.getTopLeft(card('asks')).dx, columns[1]);
    expect(tester.getTopLeft(card('broken')).dx, columns[3]);
    expect(_in(card('told'), 'All tests pass'), findsOneWidget);
    expect(_in(card('fine'), 'Close'), findsNothing);

    // Nothing to confirm, so it closes at once and can come back.
    await tester.tap(_in(card('told'), 'Close'));
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(tester.getTopLeft(card('told')).dx, columns[3]);
    expect(_in(card('told'), 'Open'), findsNothing);
    await tester.tap(_in(card('told'), 'Reopen'));
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(rooms.reopened, [
      {'assignmentId': 'told'},
    ]);
    expect(tester.getTopLeft(card('told')).dx, columns[2]);

    // The filter of the chat holds here too.
    await tester.tap(find.byKey(const Key('management-room-project')));
    await animate(tester);
    await tester.tap(find.text('SITE').last);
    await animate(tester);
    expect(rooms.boards.last, {'projectId': 'site'});
    expect(card('starts'), findsOneWidget);
    expect(card('works'), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-panel-close')));
    await settle(tester);
    expect(card('starts'), findsNothing);
    await close(tester);
  });

  testWidgets('a narrow board has sections, and a failure is said', (
    tester,
  ) async {
    final rooms = Board();
    await _enter(tester, rooms, width: 320);
    await tester.tap(find.byKey(const Key('management-room-panel-board')));
    await settle(tester);
    expect(
      find.byKey(const Key('management-room-board-sections')),
      findsOneWidget,
    );
    expect(find.text('Queued'), findsOneWidget);
    await tester.scrollUntilVisible(
      card('broken'),
      200,
      scrollable: find
          .descendant(
            of: find.byKey(const Key('management-room-board-sections')),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    rooms.refuse = true;
    await tester.drag(
      find.byKey(const Key('management-room-board-sections')),
      const Offset(0, 2000),
    );
    await settle(tester);
    await tester.tap(_in(card('starts'), 'Close'));
    await settle(tester);
    expect(find.textContaining('could not be closed'), findsOneWidget);
    // What was read before stays.
    expect(card('starts'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a phone sees the board but closes nothing', (tester) async {
    await _enter(tester, Board(features: ['board']), width: 360, phone: true);
    await tester.tap(find.byKey(const Key('management-room-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-room-panel-board')));
    await settle(tester);
    // What waits for a check is first.
    expect(card('told'), findsOneWidget);
    expect(find.text('Close'), findsNothing);

    // Finished work is a count, which says that some of it failed.
    final done = find.byKey(const Key('management-room-board-done'));
    final sections = find.descendant(
      of: find.byKey(const Key('management-room-board-sections')),
      matching: find.byType(Scrollable),
    );
    await tester.scrollUntilVisible(done, 120, scrollable: sections.first);
    expect(_in(done, '2'), findsOneWidget);
    expect(_in(done, '1 failed'), findsOneWidget);
    expect(card('fine'), findsNothing);
    await tester.tap(done);
    await settle(tester);
    await tester.scrollUntilVisible(
      card('fine'),
      120,
      scrollable: sections.first,
    );
    await close(tester);
  });

  testWidgets('an older Host has neither board nor Close', (tester) async {
    await _enter(tester, Board(features: []));
    expect(_open, findsNothing);
    expect(find.byKey(const Key('management-room-panel-board')), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(_in(_list, 'Close'), findsNothing);
    await close(tester);
  });

  testWidgets('filters board cards by Agent type including unknown types', (
    tester,
  ) async {
    final rooms = Board(
      agentTypes: const {
        'asks': 'claude',
        'works': 'antigravity',
        'starts': 'codex',
        'told': 'custom-bot',
        'fine': '',
        'broken': 'claude',
      },
    );
    final store = _MemoryFilterStore();
    final filter = AgentTypeFilterController(store: store);
    String canonical(String raw) =>
        raw.trim().toLowerCase() == 'antigravity' ? 'agy' : raw.toLowerCase();
    String label(String key) => switch (key) {
      'claude' => 'Claude Code',
      'agy' => 'Antigravity',
      'codex' => 'Codex',
      _ => key,
    };

    tester.view.physicalSize = const Size(1200, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      rooms.panel(
        agentTypeFilter: filter,
        canonicalAgentId: canonical,
        agentDisplayName: label,
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.pumpWidget(
      rooms.panel(
        width: 1100,
        agentTypeFilter: filter,
        canonicalAgentId: canonical,
        agentDisplayName: label,
      ),
    );
    await settle(tester);
    await tester.tap(_open);
    await settle(tester);

    expect(find.text('Claude Code (2)'), findsOneWidget);
    expect(find.text('Antigravity (1)'), findsOneWidget);
    expect(find.text('Codex (1)'), findsOneWidget);
    expect(find.text('custom-bot (1)'), findsOneWidget);
    expect(find.text('Unknown (1)'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey('management-room-agent-filter-claude')),
    );
    await settle(tester);
    expect(card('asks'), findsOneWidget);
    expect(card('broken'), findsOneWidget);
    expect(card('works'), findsNothing);
    expect(card('starts'), findsNothing);
    expect(find.text('No matching items'), findsNWidgets(2));
    expect(store.saved, {'claude'});

    await tester.tap(
      find.byKey(const ValueKey('management-room-agent-filter-unknown')),
    );
    await settle(tester);
    expect(card('fine'), findsOneWidget);
    expect(store.saved, {'claude', 'unknown'});

    await tester.tap(
      find.byKey(const ValueKey('management-room-agent-filter-clear')),
    );
    await settle(tester);
    expect(card('works'), findsOneWidget);
    expect(store.saved, isEmpty);
    await close(tester);
  });

  testWidgets('shows filtered-out empty state and keeps absent type at zero', (
    tester,
  ) async {
    final rooms = Board(agentTypes: const {'asks': 'claude'});
    final store = _MemoryFilterStore({'devin'});
    final filter = AgentTypeFilterController(store: store);

    tester.view.physicalSize = const Size(1200, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      rooms.panel(
        width: 1100,
        agentTypeFilter: filter,
        agentDisplayName: (key) => key == 'devin' ? 'Devin' : 'Claude Code',
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.tap(_open);
    await settle(tester);

    expect(find.text('Devin (0)'), findsOneWidget);
    expect(
      find.text('No items match the selected Agent types: Devin.'),
      findsOneWidget,
    );
    await tester.tap(
      find.byKey(const ValueKey('management-room-agent-filter-empty-clear')),
    );
    await settle(tester);
    expect(card('asks'), findsOneWidget);
    expect(store.saved, isEmpty);
    await close(tester);
  });

  testWidgets('a phone filters the Agent types with one dropdown', (
    tester,
  ) async {
    final rooms = Board(agentTypes: const {'asks': 'claude', 'works': 'codex'});
    await _enter(tester, rooms, width: 390, phone: true);
    // A phone reaches the board from the open list.
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(_open);
    await settle(tester);

    final menu = find.byKey(
      const ValueKey('management-room-agent-filter-menu'),
    );
    expect(find.byType(FilterChip), findsNothing);
    expect(tester.getSize(menu).height, greaterThanOrEqualTo(44));
    expect(_in(menu, 'All Agents'), findsOneWidget);

    await tester.tap(menu);
    await settle(tester);
    await tester.tap(
      find.byKey(const ValueKey('management-room-agent-filter-claude')),
    );
    await settle(tester);
    expect(_in(menu, 'claude'), findsOneWidget);
    // The list stays open for more choices. A press outside closes it.
    await tester.tapAt(const Offset(2, 2));
    await settle(tester);
    // A phone shows little of the board at once.
    await tester.scrollUntilVisible(
      card('asks'),
      40,
      scrollable: find.descendant(
        of: find.byKey(const Key('management-room-board-sections')),
        matching: find.byType(Scrollable),
      ),
    );
    expect(card('asks'), findsOneWidget);
    expect(card('works'), findsNothing);
    await close(tester);
  });

  testWidgets('the filter names the external Agent', (tester) async {
    final rooms = Board(agentTypes: const {'asks': 'external'});
    await _enter(tester, rooms);
    await tester.tap(_open);
    await settle(tester);
    expect(find.textContaining('External Agent'), findsWidgets);
    expect(find.textContaining('external ('), findsNothing);
    await close(tester);
  });
}
