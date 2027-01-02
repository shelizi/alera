import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alera_management_ui/src/management_room_working.dart';

import 'management_rooms_test.dart' hide main;

final accept = find.widgetWithText(FilledButton, 'Mark as Done');
final askLead = find.widgetWithText(FilledButton, 'Ask the Lead to Check');
final askFromList = find.widgetWithText(TextButton, 'Ask the Lead to Check');
const line = Key('management-room-working');
const row = ValueKey('management-room-report-$worker');

void main() {
  late Rooms rooms;

  Future<void> open(WidgetTester tester, {bool phone = false}) async {
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: !phone, phone: phone));
    await settle(tester);
  }

  setUp(() {
    rooms = Rooms()
      ..extra = {
        'features': ['accept'],
      }
      ..report('Build fixed');
  });

  for (final phone in [false, true]) {
    testWidgets('an accepted card says so and leaves the list, phone $phone', (
      tester,
    ) async {
      await open(tester, phone: phone);
      expect(find.text('Not Marked as Done'), findsOneWidget);
      expect(
        phone
            ? find.byKey(const Key('management-room-working-review'))
            : find.text('1 Not Marked as Done'),
        findsOneWidget,
      );
      await tester.ensureVisible(accept);
      await tester.pump();
      await tester.tap(accept);
      await settle(tester);
      expect(rooms.state, 'accepted');
      expect(accept, findsNothing);
      expect(find.text('Marked as Done'), findsOneWidget);
      expect(find.text('Not Marked as Done'), findsNothing);
      expect(find.byKey(line), findsNothing);
      expect(tester.takeException(), isNull);
      await close(tester);
    });

    testWidgets('the list leads to the card, phone $phone', (tester) async {
      for (var i = 0; i < 30; i++) {
        rooms.say('Note $i\n\nwith a second line');
      }
      await open(tester, phone: phone);
      expect(find.text('Build fixed'), findsNothing);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);
      expect(find.byKey(row), findsOneWidget);
      await tester.tap(find.byKey(row));
      await tester.pumpAndSettle(
        const Duration(milliseconds: 50),
        EnginePhase.sendSemanticsUpdate,
        const Duration(seconds: 5),
      );
      expect(find.text('Build fixed'), findsOneWidget);
      // The list would cover the card on a phone.
      expect(find.byKey(row), phone ? findsNothing : findsOneWidget);
      await close(tester);
    });
  }

  for (final (name, phone, features, shown) in [
    ('a computer', false, <String>[], true),
    ('a phone', true, ['stopWork'], true),
    ('a phone of an older Host', true, ['accept'], false),
  ]) {
    testWidgets('$name interrupts a worker: $shown', (tester) async {
      rooms
        ..extra = {'features': features}
        ..state = 'running';
      final stopped = <Object?>[];
      // A phone is told nothing else.
      rooms.host.answers['stopAssignment'] = (request) {
        stopped.add(request['assignmentId']);
        rooms.state = 'stopped';
        rooms.changes.add(null);
        return const <String, Object?>{};
      };
      await open(tester, phone: phone);
      final stop = find.widgetWithText(TextButton, 'Stop');
      expect(stop, shown ? findsOneWidget : findsNothing);
      if (shown) {
        await tester.ensureVisible(stop);
        await tester.pump();
        await tester.tap(stop);
        await settle(tester);
        expect(stopped, [worker]);
        expect(stop, findsNothing);
        expect(find.textContaining('could not be stopped'), findsNothing);
      }
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('a phone that only reads neither accepts nor interrupts', (
    tester,
  ) async {
    rooms.extra = {
      'features': ['accept', 'stopWork'],
    };
    for (final state in ['reported', 'running']) {
      rooms.state = state;
      rooms.host.memory.selectedRoom = '';
      await tester.pumpWidget(rooms.panel(expanded: false, readOnly: true));
      await settle(tester);
      expect(accept, findsNothing);
      expect(find.text('Stop'), findsNothing);
      await close(tester);
    }
  });

  testWidgets('a refused result says why on its card', (tester) async {
    rooms.host.answers['acceptAssignment'] = (_) => throw StateError(
      'The Agent works on this again. Accept it when it reports the next time.',
    );
    await open(tester);
    await tester.ensureVisible(accept);
    await tester.pump();
    await tester.tap(accept);
    await settle(tester);
    expect(rooms.state, 'reported');
    expect(accept, findsOneWidget);
    expect(find.byIcon(Icons.check), findsOneWidget);
    expect(find.textContaining('works on this again'), findsOneWidget);
    await close(tester);
  });

  testWidgets('only the last report of an assignment can be accepted', (
    tester,
  ) async {
    rooms.report('And the tests');
    await open(tester);
    expect(accept, findsOneWidget);
    expect(find.text('Reported'), findsOneWidget);
    expect(find.text('Not Marked as Done'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a phone of an older Host shows no button that is refused', (
    tester,
  ) async {
    rooms.extra = const {};
    await open(tester, phone: true);
    expect(accept, findsNothing);
    await close(tester);
  });

  for (final phone in [false, true]) {
    testWidgets('the lead checks its own work, phone $phone', (tester) async {
      rooms.owner = bot;
      await open(tester, phone: phone);
      expect(accept, findsNothing);
      expect(find.text('Waiting for the Lead to Check'), findsOneWidget);
      expect(
        phone
            ? find.byKey(const Key('management-room-working-review'))
            : find.text('1 Waiting for the Lead to Check'),
        findsOneWidget,
      );
      expect(find.textContaining('Not Marked as Done'), findsNothing);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);
      expect(find.byKey(row), findsOneWidget);
      // On the card and above the list.
      expect(find.text('Waiting for the Lead to Check'), findsNWidgets(2));
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);

      rooms
        ..state = 'accepted'
        ..acceptedBy = 'bot'
        ..evidence = 'Ran all tests.'
        ..changes.add(null);
      await settle(tester);
      expect(find.text('Accepted by the Lead'), findsOneWidget);
      expect(find.text('What was checked: Ran all tests.'), findsOneWidget);
      expect(find.byKey(line), findsNothing);
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('an answer to a result goes to the lead that checks it', (
    tester,
  ) async {
    rooms.owner = bot;
    await open(tester);
    await tester.tap(find.byTooltip('Reply').first);
    await tester.pump();
    await tester.enterText(input, 'The button is still gray');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': bot});
    expect(rooms.posted.single['replyTo'], 'message-1');
    await close(tester);
  });

  testWidgets('what the user accepted before looks as it did', (tester) async {
    rooms
      ..owner = bot
      ..state = 'accepted'
      ..acceptedBy = 'user'
      ..evidence = 'Accepted by the user in Alera.';
    await open(tester);
    expect(find.text('Accepted'), findsOneWidget);
    expect(find.textContaining('What was checked'), findsNothing);
    await close(tester);
  });

  for (final owner in ['user', bot]) {
    for (final phone in [false, true]) {
      testWidgets('the button asks the lead, work of $owner, phone $phone', (
        tester,
      ) async {
        rooms
          ..owner = owner
          ..leadCheck = 'open';
        await open(tester, phone: phone);
        expect(accept, findsNothing);
        expect(find.text('Not Checked Yet'), findsOneWidget);
        expect(
          phone
              ? find.byKey(const Key('management-room-working-review'))
              : find.text('1 Not Checked Yet'),
          findsOneWidget,
        );
        await tester.ensureVisible(askLead);
        await tester.pump();
        await tester.tap(askLead);
        await settle(tester);
        expect(rooms.leadAsked, [
          {'assignmentId': worker},
        ]);
        expect(rooms.state, 'reported', reason: 'nothing is accepted by it');
        expect(askLead, findsNothing);
        expect(find.text('Waiting for the Lead to Check'), findsOneWidget);
        expect(
          phone
              ? find.byKey(const Key('management-room-working-review'))
              : find.text('1 Waiting for the Lead to Check'),
          findsOneWidget,
        );

        rooms
          ..leadCheck = 'checking'
          ..changes.add(null);
        await settle(tester);
        expect(askLead, findsNothing);
        expect(find.text('The Lead Is Checking'), findsOneWidget);
        // The line and the list say so too, not that it still waits.
        expect(
          phone
              ? find.byKey(const Key('management-room-working-review'))
              : find.text('The Lead Is Checking 1'),
          findsOneWidget,
        );
        expect(find.textContaining('Waiting for the Lead'), findsNothing);
        await tester.tap(find.byKey(const Key('management-room-working-all')));
        await settle(tester);
        expect(find.text('The Lead Is Checking'), findsNWidgets(2));
        expect(
          find.descendant(
            of: find.byKey(row),
            matching: find.byType(ManagementBusySign),
          ),
          findsOneWidget,
        );
        await tester.tap(find.byKey(const Key('management-room-working-all')));
        await settle(tester);
        // It ended its turn without a decision.
        rooms
          ..leadCheck = 'open'
          ..changes.add(null);
        await settle(tester);
        expect(askLead, findsOneWidget);
        expect(tester.takeException(), isNull);
        await close(tester);
      });

      testWidgets('the list asks the lead too, work of $owner, phone $phone', (
        tester,
      ) async {
        rooms
          ..owner = owner
          ..leadCheck = 'open';
        await open(tester, phone: phone);
        await tester.tap(find.byKey(const Key('management-room-working-all')));
        await settle(tester);
        await tester.tap(askFromList);
        await settle(tester);
        expect(rooms.leadAsked, hasLength(1));
        expect(askFromList, findsNothing);
        expect(find.text('Not Checked Yet'), findsNothing);
        // The list stays open, now with the other heading.
        expect(find.text('Waiting for the Lead to Check'), findsNWidgets(2));
        expect(tester.takeException(), isNull);
        await close(tester);
      });
    }
  }

  testWidgets('a check that cannot start says why', (tester) async {
    rooms
      ..leadCheck = 'open'
      ..host.answers['askLeadToCheck'] = (_) =>
          throw StateError('The user paused this Bot.');
    await open(tester);
    await tester.ensureVisible(askLead);
    await tester.pump();
    await tester.tap(askLead);
    await settle(tester);
    expect(find.textContaining('The user paused this Bot.'), findsOneWidget);
    expect(askLead, findsOneWidget);

    rooms
      ..leadCheck = 'asked'
      ..leadCheckProblem = 'The Bot is archived.'
      ..changes.add(null);
    await settle(tester);
    expect(askLead, findsNothing);
    await close(tester);
  });

  testWidgets('who may only read cannot ask the lead', (tester) async {
    rooms.leadCheck = 'open';
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false, readOnly: true));
    await settle(tester);
    expect(askLead, findsNothing);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(askFromList, findsNothing);
    await close(tester);
  });

  testWidgets('progress after acceptance is told apart', (tester) async {
    rooms.continues = 'earlier';
    await open(tester);
    expect(find.text('New Progress After Acceptance'), findsOneWidget);
    expect(accept, findsOneWidget);
    await close(tester);
  });
}
