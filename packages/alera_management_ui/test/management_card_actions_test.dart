import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_card_actions.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _changes = Key('management-review-changes');
const _graph = Key('management-review-graph');
const _handNow = ValueKey('management-hand-now-$worker');

class _Waiting extends Rooms {
  _Waiting({required this.waits});
  final bool waits;

  @override
  List<Map<String, Object?>> get work => [
    {...super.work.single, if (waits) 'mergeUntil': '2026-12-25T10:05:00Z'},
  ];
}

/// A card of an Agent for [event], or what it says while it still works.
Rooms _rooms(String? event, {bool waits = false}) => _Waiting(waits: waits)
  ..unread = 0
  ..extra = {
    'features': ['review', 'stopWork', 'accept'],
  }
  ..state = event ?? 'running'
  ..say(
    'Stopped here.',
    more: {
      'author': 'worker',
      'authorId': worker,
      'authorName': 'Codex',
      'event': ?event,
      'assignmentId': worker,
    },
  );

Future<void> _show(WidgetTester tester, Rooms rooms, double width) async {
  tester.view
    ..physicalSize = Size(width, 900)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  rooms.host.memory.selectedRoom = '';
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

/// The buttons keep their order and height, start where the words do, and only
/// go to another line when they do not fit.
void _expectOneRow(WidgetTester tester, {required bool waits}) {
  final row = find.byType(ManagementCardActions);
  expect(row, findsOneWidget);
  final area = tester.getRect(row);
  final buttons = [
    if (waits) find.byKey(_handNow),
    if (find.text('Mark as Done').evaluate().isNotEmpty)
      find.ancestor(
        of: find.text('Mark as Done'),
        matching: find.byWidgetPredicate((w) => w is ButtonStyleButton),
      ),
    find.byType(ManagementOpenAgentButton),
    find.byKey(_changes),
    find.byKey(_graph),
    if (find.text('Stop').evaluate().isNotEmpty)
      find.widgetWithText(TextButton, 'Stop'),
  ];
  // The main button comes first, before "Handle Now".
  if (waits && find.text('Mark as Done').evaluate().isNotEmpty) {
    buttons.insert(0, buttons.removeAt(1));
  }
  var previous = tester.getRect(buttons.first);
  expect(previous.left, moreOrLessEquals(area.left));
  for (final button in buttons.skip(1)) {
    final rect = tester.getRect(button);
    expect(rect.height, 44);
    if (moreOrLessEquals(previous.center.dy).matches(rect.center.dy, {})) {
      expect(rect.left, moreOrLessEquals(previous.right + 6));
    } else {
      expect(rect.top, greaterThan(previous.bottom));
      expect(rect.left, moreOrLessEquals(area.left));
      expect(previous.right + 6 + rect.width, greaterThan(area.right));
    }
    expect(rect.right, lessThanOrEqualTo(area.right));
    previous = rect;
  }
  final words = tester.getRect(find.textContaining('Stopped here.').first);
  expect(area.left, moreOrLessEquals(words.left));
}

void main() {
  // An overflow fails a test by itself.
  for (final width in const [360.0, 393.0, 430.0]) {
    for (final event in const [
      null,
      'reported',
      'needsInput',
      'failed',
      'accepted',
    ]) {
      testWidgets('one row on a ${event ?? 'progress'} card at $width', (
        tester,
      ) async {
        await _show(tester, _rooms(event), width);
        _expectOneRow(tester, waits: false);
        expect(find.text('Git Graph'), findsNothing);
        expect(find.byTooltip('View Changes'), findsOneWidget);
        expect(find.byTooltip('Git Graph'), findsOneWidget);
        await close(tester);
      });
    }

    testWidgets('a waiting report starts with Handle Now at $width', (
      tester,
    ) async {
      await _show(tester, _rooms('reported', waits: true), width);
      _expectOneRow(tester, waits: true);
      await close(tester);
    });
  }
}
