import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show id;
import 'management_rooms_test.dart' hide main;

/// The lead asks for something, and maybe a worker beside it.
class _Lead extends Rooms {
  _Lead({this.request = 'key', this.worker = false}) {
    host.answers['permission'] = (request) {
      answered.add(request);
      if (refuse) throw StateError('gone');
      this.request = null;
      changes.add(null);
      return {'saved': true};
    };
    host.answers['answerWorkerApproval'] = (_) {
      worker = false;
      changes.add(null);
      return {'saved': true};
    };
  }
  String? request;
  bool worker;
  final answered = <ManagementJson>[];

  Object? approval() => request == null
      ? null
      : {
          'id': request,
          'title': 'Run tests',
          'detail': '{}',
          'since': '2026-12-25T10:00:00Z',
          'managementSessionId': id,
          'generation': 'g1',
          'turnId': 't1',
          'permission': {
            'key': request,
            'params': {
              'toolCall': {'toolCallId': 'call'},
              'options': [
                {'optionId': 'once', 'name': 'Allow', 'kind': 'allow_once'},
                {'optionId': 'ever', 'name': 'Allow', 'kind': 'allow_always'},
                {'optionId': 'no', 'name': 'Deny', 'kind': 'reject_once'},
              ],
            },
            'review': {
              'reason': 'ready',
              'selectableOptionIds': ['once', 'ever', 'no'],
              'toolCall': {
                'title': 'Run tests',
                'rawInput': {'command': 'cargo test --workspace'},
              },
            },
            'submitted': false,
          },
        };

  @override
  Map<String, Object?> get extra => {
    'features': ['approvals'],
    'lead': {
      'id': bot,
      'name': 'Scout',
      'chatId': id,
      'phase': 'running',
      'approval': approval(),
    },
  };

  @override
  List<ManagementJson> get work => [
    if (worker)
      {
        'id': 'Codex',
        'title': 'Task',
        'state': 'needsInput',
        'projectId': 'app',
        'workspaceId': 'main',
        'profileName': 'Codex',
        'activity': {'state': 'waiting'},
        'approval': {'id': 'ask', 'title': 'Delete a file', 'detail': ''},
      },
  ];
}

final _card = find.byKey(const ValueKey('management-permission'));
final _allow = find.widgetWithText(FilledButton, 'Allow');
final _deny = find.widgetWithText(OutlinedButton, 'Deny');

Future<void> _open(
  WidgetTester tester,
  _Lead rooms, {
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
  testWidgets('the lead asks once, with the answers of its own chat', (
    tester,
  ) async {
    for (final width in [760.0, 320.0]) {
      final rooms = _Lead();
      await _open(tester, rooms, width: width);
      expect(tester.takeException(), isNull);
      expect(_card, findsOneWidget);
      expect(find.text('cargo test --workspace'), findsOneWidget);
      expect(find.textContaining('asks for your permission'), findsOneWidget);
      expect(find.textContaining('Allow ('), findsOneWidget);
      // It waits and does not count as working.
      expect(
        find.textContaining('Scout · Waits for Your Answer'),
        findsOneWidget,
      );
      // A click meant for something else cannot allow it, nor can Enter.
      expect(tester.widget<FilledButton>(_allow).enabled, isFalse);
      await _wait(tester);
      Focus.of(tester.element(find.text('Allow'))).requestFocus();
      await settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
      expect(rooms.answered, isEmpty);
      await tester.tap(_allow);
      await settle(tester);
      expect(rooms.answered, [
        {
          'managementSessionId': id,
          'generation': 'g1',
          'turnId': 't1',
          'permissionKey': 'key',
          'optionId': 'once',
        },
      ]);
      expect(_card, findsNothing);
      await close(tester);
    }
  });

  testWidgets('a refused answer keeps the request, and a cross cancels it', (
    tester,
  ) async {
    final rooms = _Lead();
    await _open(tester, rooms);
    await _wait(tester);
    rooms.refuse = true;
    await tester.tap(_deny);
    await settle(tester);
    expect(find.textContaining('The answer was not given'), findsOneWidget);
    expect(_card, findsOneWidget);
    rooms.refuse = false;
    await tester.tap(
      find.descendant(of: _card, matching: find.byTooltip('Cancel')),
    );
    await settle(tester);
    expect(rooms.answered.last, containsPair('optionId', null));
    expect(_card, findsNothing);
    await close(tester);
  });

  testWidgets('the lead and a worker take turns', (tester) async {
    final rooms = _Lead(request: null, worker: true);
    await _open(tester, rooms);
    rooms.request = 'later';
    rooms.changes.add(null);
    await _wait(tester);
    // The one that was there keeps its place.
    expect(find.text('Delete a file'), findsOneWidget);
    expect(_card, findsNothing);
    expect(find.textContaining('2 are waiting'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-room-deny')));
    await settle(tester);
    expect(find.text('Delete a file'), findsNothing);
    expect(_card, findsOneWidget);
    expect(find.textContaining('are waiting'), findsNothing);
    await _wait(tester);
    await close(tester);
  });

  testWidgets('a phone does not show it', (tester) async {
    await _open(tester, _Lead(), width: 360, phone: true);
    expect(_card, findsNothing);
    await close(tester);
  });

  test('a request that cannot be answered exactly is left out', () {
    final whole = managementJson(_Lead().approval());
    expect(ManagementLeadApproval.fromJson(whole)?.key, '$id/g1/t1/key');
    for (final missing in ['id', 'generation', 'turnId', 'permission']) {
      expect(
        ManagementLeadApproval.fromJson({...whole}..remove(missing)),
        isNull,
      );
    }
    expect(ManagementLeadApproval.fromJson(null), isNull);
  });
}
