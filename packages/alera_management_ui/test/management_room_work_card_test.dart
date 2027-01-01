import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_room_sent.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _title = 'Add timing and counters';
const _order = '使用者原話：「還有什麼可以平行作業的先做吧」\n\n彙總：補上計時。';
const _changes = Key('management-review-changes');
const _graph = Key('management-review-graph');
final _heading = find.byKey(const ValueKey('management-work-title-message-1'));
final _quote = find.byKey(const ValueKey('management-quote-message-1'));

Rooms _rooms(String event, {String title = _title}) => _Titled(title)
  ..unread = 0
  ..extra = {
    'features': ['review', 'stopWork', 'accept'],
  }
  ..state = event
  ..say(
    'Stopped here.',
    more: {
      'author': 'worker',
      'authorId': worker,
      'authorName': 'Codex',
      'event': event,
      'assignmentId': worker,
      'quote': {'authorName': 'Lead', 'text': _order},
    },
  );

class _Titled extends Rooms {
  _Titled(this.title);
  final String title;

  @override
  List<Map<String, Object?>> get work => [
    {
      ...super.work.single,
      'title': title,
      'workspaceName': 'fix/a-branch-with-a-very-long-name-that-does-not-fit',
    },
  ];
}

Future<void> _show(
  WidgetTester tester,
  Rooms rooms,
  double width, {
  double scale = 1,
}) async {
  tester.view
    ..physicalSize = Size(width, 900)
    ..devicePixelRatio = 1;
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  // A narrow panel lists no chats, so the group chat is chosen up front.
  rooms.host.memory.selectedRoom = '';
  // Without lead settings no line about a missing lead takes the height.
  rooms.settings = false;
  await tester.pumpWidget(
    rooms.panel(
      phone: true,
      expanded: false,
      width: width,
      height: 900,
      openWorker: (_) async => true,
      openReview: (_, _) {},
    ),
  );
  await settle(tester);
}

class _External extends Rooms {
  @override
  List<Map<String, Object?>> get work => [
    {
      ...super.work.single,
      'tabId': null,
      'agentType': 'external',
      'external': {
        'number': 7,
        'agentName': 'Dot',
        'riskPaths': ['package.json'],
      },
    },
  ];
}

void main() {
  testWidgets('a card of an external Agent offers no Terminal', (tester) async {
    final rooms = _External()
      ..unread = 0
      ..state = 'running'
      ..say(
        'Working.',
        more: {
          'author': 'worker',
          'authorId': worker,
          'authorName': 'Dot',
          'event': 'running',
          'assignmentId': worker,
        },
      );
    await _show(tester, rooms, 360);
    expect(find.byType(ManagementOpenAgentButton), findsNothing);
    expect(find.textContaining('#7'), findsOneWidget);
    expect(find.textContaining('package.json'), findsOneWidget);
    // A phone cannot ask the Host for the sentence.
    expect(find.text('Dispatch Now'), findsNothing);
    await close(tester);
  });

  // An overflow fails a test by itself.
  for (final width in const [360.0, 390.0, 480.0]) {
    testWidgets('a narrow card leads with its title at $width', (tester) async {
      await _show(tester, _rooms('stopped'), width);
      expect(find.text(_title), findsOneWidget);
      expect(_quote, findsNothing);

      final open = find.byType(ManagementOpenAgentButton);
      final buttons = [open, find.byKey(_changes), find.byKey(_graph)];
      final middle = tester.getCenter(open).dy;
      for (final button in buttons) {
        expect(tester.getCenter(button).dy, moreOrLessEquals(middle));
        expect(tester.getSize(button).height, greaterThanOrEqualTo(44));
      }
      expect(find.byTooltip('View Changes'), findsOneWidget);
      expect(find.byTooltip('Git Graph'), findsOneWidget);
      expect(find.text('Git Graph'), findsNothing);

      await tester.tap(_heading);
      await settle(tester);
      expect(_quote, findsOneWidget);
      expect(find.textContaining('使用者原話'), findsNothing);
      expect(find.textContaining('還有什麼可以平行作業'), findsOneWidget);
      await close(tester);
    });
  }

  testWidgets('a wide card keeps the words of its buttons', (tester) async {
    await _show(tester, _rooms('stopped'), 900);
    expect(find.text('View Changes'), findsOneWidget);
    expect(find.text('Git Graph'), findsOneWidget);
    expect(_quote, findsNothing);
    await tester.tap(_heading);
    await settle(tester);
    expect(_quote, findsOneWidget);
    await close(tester);
  });

  testWidgets('large text and a long title still fit', (tester) async {
    final long = List.filled(12, 'measure everything').join(' ');
    await _show(tester, _rooms('stopped', title: long), 360, scale: 1.6);
    expect(tester.widget<Text>(find.text(long)).maxLines, 2);
    expect(find.byKey(_changes), findsOneWidget);
    expect(find.byKey(_graph), findsOneWidget);
    await close(tester);
  });

  testWidgets('work without a title keeps its quote', (tester) async {
    await _show(tester, _rooms('stopped', title: ''), 360);
    expect(_quote, findsOneWidget);
    expect(find.textContaining('使用者原話'), findsNothing);
    await close(tester);
  });

  for (final event in const [
    'running',
    'reported',
    'accepted',
    'failed',
    'stopped',
  ]) {
    testWidgets('a narrow $event card keeps its buttons', (tester) async {
      await _show(tester, _rooms(event), 360);
      expect(find.byType(ManagementOpenAgentButton), findsWidgets);
      expect(find.byKey(_changes), findsOneWidget);
      expect(find.byKey(_graph), findsOneWidget);
      if (event == 'reported') {
        expect(find.text('Mark as Done'), findsOneWidget);
      }
      if (event == 'running') expect(find.text('Stop'), findsOneWidget);
      await close(tester);
    });
  }

  testWidgets('a narrow line to an Agent names its work', (tester) async {
    final rooms = _Titled(_title)
      ..unread = 0
      ..say(
        _order,
        more: {
          'author': 'bot',
          'authorName': 'Scout',
          'target': {'kind': 'assignment', 'id': worker, 'name': 'Claude Code'},
          'delivery': 'delivered',
        },
      );
    await _show(tester, rooms, 360);
    expect(find.text('Claude'), findsOneWidget);
    expect(find.text(_title), findsOneWidget);
    expect(find.textContaining('使用者原話'), findsNothing);
    await close(tester);
  });

  test('what introduces the words of the user is skipped', () {
    for (final (said, start) in const [
      (_order, '「還有什麼可以平行作業的先做吧」'),
      ('使用者原話：\n\n「做吧」', '「做吧」'),
      ('**使用者原話**：做吧', '做吧'),
      ('用户原话: 做吧', '做吧'),
      ('Fix the build', 'Fix the build'),
    ]) {
      expect(managementSaidStart(said), start);
    }
  });
}
