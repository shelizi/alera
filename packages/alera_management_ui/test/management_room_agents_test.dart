import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// Three open Agents, of which nobody added any.
class Agents extends Rooms {
  Agents() {
    extra = {
      'features': ['followAgents'],
    };
    host.answers['roomAgents'] = (_) => {'agents': agents};
    host.answers['followRoomAgent'] = (request) {
      followed.add(request);
      if (refuse) throw StateError('gone');
      final agent = agents.firstWhere(
        (agent) => agent['tabId'] == request['tabId'],
      );
      agent['link'] = 'followed';
      agent['assignmentId'] = 'added-${agent['tabId']}';
      return {'agents': agents};
    };
    host.answers['unfollowRoomAgent'] = (request) {
      unfollowed.add(request);
      final agent = agents.firstWhere(
        (agent) => agent['assignmentId'] == request['assignmentId'],
      );
      agent['link'] = 'none';
      agent['assignmentId'] = null;
      return {'agents': agents};
    };
  }
  final followed = <ManagementJson>[];
  final unfollowed = <ManagementJson>[];
  String? activityState;
  @override
  List<ManagementJson> get work => [
    {
      ...super.work.single,
      if (activityState != null) 'activity': {'state': activityState},
    },
  ];
  final agents = [
    for (final (tab, name, state, project, resumed, problem) in [
      ('one', 'Tidy the docs', 'working', 'app', false, null),
      ('two', 'Older login work', 'done', 'site', true, null),
      ('three', 'Quiet helper', null, 'app', false, 'noStatus'),
    ])
      <String, Object?>{
        'tabId': tab,
        'workspaceId': 'main',
        'workspaceName': 'main',
        'projectId': project,
        'projectName': project.toUpperCase(),
        'title': name,
        'agentType': 'codex',
        'agentName': 'Codex',
        'state': state,
        'since': null,
        'resumed': resumed,
        'problem': problem,
        'link': 'none',
        'assignmentId': null,
        'botName': null,
      },
  ];
}

final _button = find.byIcon(Icons.group_add_outlined);
Finder _row(String tab) => find.byKey(ValueKey('management-room-agent-$tab'));
Finder _in(String tab, String text) =>
    find.descendant(of: _row(tab), matching: find.text(text));

void main() {
  late Agents rooms;
  setUp(() => rooms = Agents());

  Future<void> open(
    WidgetTester tester, {
    bool phone = false,
    bool readOnly = false,
  }) async {
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(expanded: !phone, phone: phone, readOnly: readOnly),
    );
    await settle(tester);
  }

  for (final phone in [false, true]) {
    testWidgets('an Agent is added and taken out in the chat, phone $phone', (
      tester,
    ) async {
      await open(tester, phone: phone);
      if (phone) {
        await tester.tap(find.byKey(const Key('management-room-more')));
        await tester.pumpAndSettle();
        await tester.tap(
          find.byKey(const ValueKey('management-room-panel-agents')),
        );
      } else {
        await tester.tap(_button);
      }
      await settle(tester);
      expect(
        find.descendant(
          of: _row('two'),
          matching: find.textContaining('Does Not Report to the Chat'),
        ),
        findsOneWidget,
      );
      await tester.scrollUntilVisible(
        _row('three'),
        60,
        scrollable: find.descendant(
          of: find.byKey(const Key('management-room-agents')),
          matching: find.byType(Scrollable),
        ),
      );
      expect(_in('three', 'Add to Chat'), findsNothing);
      // Nobody knows what it does, so it is not called idle.
      for (final (label, found) in [
        ('State Unknown', findsOneWidget),
        ('Idle', findsNothing),
      ]) {
        expect(
          find.descendant(
            of: _row('three'),
            matching: find.textContaining(label),
          ),
          found,
        );
      }
      await tester.ensureVisible(_row('one'));
      await tester.pump();
      // The one that lost its work comes first.
      expect(
        tester
            .getTopLeft(
              find.byKey(
                const ValueKey('management-room-agent-two'),
                skipOffstage: false,
              ),
            )
            .dy,
        lessThan(tester.getTopLeft(_row('one')).dy),
      );
      await tester.tap(_in('one', 'Add to Chat'));
      await settle(tester);
      expect(rooms.followed, [
        {'workspaceId': 'main', 'tabId': 'one'},
      ]);
      expect(find.text('In the Chat'), findsOneWidget);
      await tester.ensureVisible(_in('one', 'Remove from Chat'));
      await tester.tap(_in('one', 'Remove from Chat'));
      await settle(tester);
      expect(rooms.unfollowed, [
        {'assignmentId': 'added-one'},
      ]);
      expect(find.text('In the Chat'), findsNothing);
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('offline the entrances stay and only acting waits', (
    tester,
  ) async {
    rooms.extra = {...rooms.extra, 'liveReplies': false};
    await open(tester);
    await tester.tap(_button);
    await settle(tester);
    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    expect(_button, findsOneWidget);
    final add = tester.widget<FilledButton>(
      find.descendant(of: _row('one'), matching: find.byType(FilledButton)),
    );
    expect(add.onPressed, isNull);
    final replies = find.byKey(const Key('management-room-replies'));
    expect(replies, findsOneWidget);
    await tester.tap(replies);
    await tester.pumpAndSettle();
    expect(find.text('Show Everything Live'), findsNothing);
    await close(tester);
  });

  testWidgets('a phone that may only read adds nothing', (tester) async {
    await open(tester, readOnly: true);
    // Its header is narrow, so the Agents are in the menu.
    await tester.tap(find.byKey(const Key('management-room-more')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('management-room-panel-agents')),
    );
    await settle(tester);
    expect(_row('one'), findsOneWidget);
    expect(find.text('Add to Chat'), findsNothing);
    await close(tester);
  });

  testWidgets('an older Host offers no Agents', (tester) async {
    rooms.extra = const {};
    await open(tester);
    expect(_button, findsNothing);
    await tester.enterText(input, '@tidy');
    await settle(tester);
    expect(find.text('Tidy the docs'), findsNothing);
    await close(tester);
  });

  testWidgets('a mention adds the Agent before it gets the message', (
    tester,
  ) async {
    await open(tester);
    await tester.enterText(input, 'Go on @tidy');
    await settle(tester);
    await settle(tester);
    expect(find.textContaining('added when you send'), findsOneWidget);
    await tester.tap(find.text('Tidy the docs'));
    await settle(tester);
    expect(find.text('Add to Chat and Send to: Tidy the docs'), findsOneWidget);
    expect(rooms.followed, isEmpty);

    // Nothing is sent to an Agent that was not added.
    rooms.refuse = true;
    await tester.tap(find.byKey(const Key('management-room-send')));
    await settle(tester);
    expect(rooms.followed, hasLength(1));
    expect(rooms.posted, isEmpty);
    rooms.refuse = false;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    expect(rooms.followed, hasLength(2));
    expect(rooms.posted.single['target'], {
      'kind': 'assignment',
      'id': 'added-one',
    });
    expect(rooms.posted.single['projectId'], 'app');
    await close(tester);
  });

  testWidgets(
    'expanded working list shows other running Agents without changing the count',
    (tester) async {
      rooms.agents.add({
        'tabId': 'four',
        'workspaceId': 'main',
        'workspaceName': 'main',
        'projectId': 'app',
        'projectName': 'APP',
        'title': 'Hooks disabled worker',
        'agentType': 'copilot',
        'agentName': 'Copilot',
        'state': 'working',
        'since': null,
        'resumed': false,
        'problem': 'hooksOff',
        'link': 'none',
        'assignmentId': null,
        'botName': null,
      });
      final previousFollow = rooms.host.answers['followRoomAgent']!;
      rooms.host.answers['followRoomAgent'] = (request) {
        final answer = previousFollow(request);
        rooms.state = 'running';
        rooms.activityState = 'working';
        rooms.changes.add(null);
        return answer;
      };
      rooms.state = 'stopped';
      await open(tester);
      // No chat worker runs yet, only unfollowed running Agents.
      expect(find.text('Other Running Agents'), findsOneWidget);
      expect(find.textContaining('Working'), findsNothing);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);
      expect(
        find.byKey(const Key('management-room-other-agents')),
        findsOneWidget,
      );
      final firstOther = find.byKey(
        const ValueKey('management-room-other-agent-one'),
      );
      final blockedOther = find.byKey(
        const ValueKey('management-room-other-agent-four'),
      );
      expect(firstOther, findsOneWidget);
      expect(blockedOther, findsOneWidget);
      // Idle and statusless non-running Agents stay out of this section.
      expect(
        find.byKey(const ValueKey('management-room-other-agent-two')),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('management-room-other-agent-three')),
        findsNothing,
      );
      // Unfollowable running Agent explains why instead of showing a button.
      expect(
        find.descendant(
          of: blockedOther,
          matching: find.textContaining('Status Hooks are off'),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(of: blockedOther, matching: find.text('Add to Chat')),
        findsNothing,
      );
      await tester.tap(
        find.descendant(of: firstOther, matching: find.text('Add to Chat')),
      );
      await settle(tester);
      expect(rooms.followed, [
        {'workspaceId': 'main', 'tabId': 'one'},
      ]);
      expect(firstOther, findsNothing);
      expect(
        find.descendant(
          of: find.byKey(const Key('management-room-working')),
          matching: find.textContaining('Working'),
        ),
        findsOneWidget,
      );
      expect(find.textContaining('2 Working'), findsNothing);
      expect(tester.takeException(), isNull);
      await close(tester);
    },
  );

  testWidgets('read-only mode hides Add to Chat in Other Running Agents', (
    tester,
  ) async {
    rooms.state = 'running';
    rooms.activityState = 'working';
    await open(tester, readOnly: true);
    // Only the in-chat worker is counted in the summary line.
    expect(
      find.descendant(
        of: find.byKey(const Key('management-room-working')),
        matching: find.textContaining('Working'),
      ),
      findsOneWidget,
    );
    expect(find.textContaining('2 Working'), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(
      find.byKey(const ValueKey('management-room-other-agent-one')),
      findsOneWidget,
    );
    expect(find.text('Add to Chat'), findsNothing);
    await close(tester);
  });
}
