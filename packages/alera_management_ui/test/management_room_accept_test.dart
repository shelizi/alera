import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

final accept = find.widgetWithText(FilledButton, 'Accept');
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
      expect(find.text('Reported, Not Checked'), findsOneWidget);
      expect(find.text('1 Not Accepted Yet'), findsOneWidget);
      await tester.ensureVisible(accept);
      await tester.tap(accept);
      await settle(tester);
      expect(rooms.state, 'accepted');
      expect(accept, findsNothing);
      expect(find.text('Accepted'), findsOneWidget);
      expect(find.text('Reported, Not Checked'), findsNothing);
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
      await tester.tap(find.byKey(line));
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
    expect(find.text('Reported, Not Checked'), findsOneWidget);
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

  testWidgets('progress after acceptance is told apart', (tester) async {
    rooms.continues = 'earlier';
    await open(tester);
    expect(find.text('New Progress After Acceptance'), findsOneWidget);
    expect(accept, findsOneWidget);
    await close(tester);
  });
}
