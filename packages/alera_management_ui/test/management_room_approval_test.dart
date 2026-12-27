import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// Workers that ask to be allowed something.
class _Asking extends Rooms {
  _Asking(this.waiting, {bool offered = true}) {
    extra = {
      'features': [if (offered) 'approvals'],
    };
    host.answers['answerWorkerApproval'] = (request) {
      answered.add(request);
      if (refuse) throw StateError('gone');
      waiting.removeWhere((name) => 'ask-$name' == request['approvalId']);
      changes.add(null);
      return {'saved': true};
    };
  }
  final List<String> waiting;
  final answered = <ManagementJson>[];

  @override
  List<ManagementJson> get work => [
    for (final name in waiting)
      {
        'id': name,
        'title': 'Task of $name',
        'state': 'needsInput',
        'projectId': 'app',
        'workspaceId': 'main',
        'workspaceName': 'main',
        'profileName': name,
        'tabId': 'tab',
        'canBeTold': false,
        'activity': {'state': 'waiting'},
        'approval': {
          'id': 'ask-$name',
          'title': 'Run a command as $name',
          'detail': [for (var i = 0; i < 60; i++) 'line $i'].join('\n'),
          'since': '2026-12-25T10:00:00Z',
        },
      },
  ];
}

final _allow = find.byKey(const Key('management-room-allow'));
final _deny = find.byKey(const Key('management-room-deny'));
bool _enabled(WidgetTester tester, Finder button) =>
    tester.widget<OutlinedButton>(button).enabled;

Future<void> _open(
  WidgetTester tester,
  _Asking rooms, {
  double width = 760,
  bool phone = false,
}) async {
  await tester.pumpWidget(rooms.panel(phone: phone));
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
  await tester.pumpWidget(rooms.panel(width: width, phone: phone));
  await settle(tester);
}

Future<void> _wait(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 1));
  await settle(tester);
}

void main() {
  testWidgets('the whole request can be read, and only a click allows', (
    tester,
  ) async {
    for (final width in [760.0, 320.0]) {
      final rooms = _Asking(['Codex']);
      await _open(tester, rooms, width: width);
      expect(find.text('Run a command as Codex'), findsOneWidget);
      // Right above the line that says who works.
      expect(
        tester.getBottomLeft(_allow).dy,
        lessThan(
          tester
              .getTopLeft(find.byKey(const Key('management-room-working')))
              .dy,
        ),
      );
      // A click meant for something else cannot allow it.
      expect(_enabled(tester, _allow), isFalse);
      await _wait(tester);
      expect(_enabled(tester, _allow), isTrue);
      final detail = find.byKey(const Key('management-room-approval-detail'));
      final answers = tester.getTopLeft(_allow).dy;
      expect(tester.getRect(detail).bottom, greaterThan(answers));
      await tester.drag(
        find.text('Run a command as Codex'),
        const Offset(0, -5000),
      );
      await settle(tester);
      expect(tester.getRect(detail).bottom, lessThanOrEqualTo(answers));

      // Neither Enter in the composer nor on the button itself.
      await tester.tap(input);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      final focus = Focus.of(
        tester.element(
          find.descendant(of: _allow, matching: find.text('Allow')),
        ),
      )..requestFocus();
      await settle(tester);
      expect(focus.hasFocus, isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyEvent(LogicalKeyboardKey.numpadEnter);
      await settle(tester);
      expect(rooms.answered, isEmpty);
      await tester.tap(_allow);
      await settle(tester);
      expect(rooms.answered, [
        {'assignmentId': 'Codex', 'approvalId': 'ask-Codex', 'allow': true},
      ]);
      expect(_allow, findsNothing);
      await close(tester);
    }
  });

  testWidgets('one after the other, and a newer one takes no place', (
    tester,
  ) async {
    final rooms = _Asking(['Codex']);
    await _open(tester, rooms);
    rooms.waiting.insert(0, 'Claude');
    rooms.changes.add(null);
    await _wait(tester);
    expect(find.text('Run a command as Codex'), findsOneWidget);
    expect(find.textContaining('2 are waiting'), findsOneWidget);
    // A refused answer keeps the request.
    rooms.refuse = true;
    await tester.tap(_deny);
    await settle(tester);
    expect(find.textContaining('The answer was not given'), findsOneWidget);
    expect(find.text('Run a command as Codex'), findsOneWidget);
    rooms.refuse = false;
    await tester.tap(_deny);
    await settle(tester);
    expect(rooms.answered.last['allow'], isFalse);
    expect(find.text('Run a command as Claude'), findsOneWidget);
    // The next one waits again before it can be allowed.
    expect(_enabled(tester, _allow), isFalse);
    await _wait(tester);
    await close(tester);
  });

  testWidgets('neither a phone nor an older Host shows one', (tester) async {
    await _open(tester, _Asking(['Codex'], offered: false));
    expect(_allow, findsNothing);
    await close(tester);
    await _open(tester, _Asking(['Codex']), width: 360, phone: true);
    expect(_allow, findsNothing);
    await close(tester);
  });
}
