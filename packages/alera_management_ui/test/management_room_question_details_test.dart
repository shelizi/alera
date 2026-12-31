import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_card.dart';
import 'package:alera_management_ui/src/management_room_question.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementRoomQuestions _asked(String details, {bool confirms = false}) =>
    ManagementRoomQuestions.fromJson({
      'open': true,
      'answers': null,
      'details': details,
      if (confirms) 'confirm': {'affects': 'Everyone gets it.'},
      'items': [
        {
          'question': 'Go on?',
          'multiple': false,
          'options': [
            {'label': 'Agree', 'description': ''},
            {'label': "Don't", 'description': ''},
          ],
        },
      ],
    })!;

void main() {
  Future<void> show(
    WidgetTester tester,
    ManagementRoomQuestions asked, {
    bool touch = false,
  }) => tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 320,
              child: ManagementRoomQuestionCard(
                asked: asked,
                choices: ManagementRoomChoices(1),
                onAnswer: (_, _) async => true,
                touch: touch,
              ),
            ),
          ),
        ),
      ),
    ),
  );

  for (final (confirms, touch) in [
    (false, false),
    (true, false),
    (true, true),
  ]) {
    testWidgets(
      'long details are folded above the question, confirms: $confirms, touch: $touch',
      (tester) async {
        final details = List.filled(80, 'many words').join(' ');
        await show(tester, _asked(details, confirms: confirms), touch: touch);
        expect(tester.takeException(), isNull);
        final button = find.byKey(
          Key(confirms ? 'management-room-agree' : 'management-room-answer'),
        );
        final question = find.text('Go on?');
        expect(
          tester.getTopLeft(find.text(details)).dy,
          lessThan(tester.getTopLeft(question).dy),
        );
        // Both are in view while the details are folded.
        expect(tester.getBottomLeft(button).dy, lessThan(600));
        await tester.tap(find.text('Show More'));
        await tester.pump();
        expect(find.text('Show Less'), findsOneWidget);
      },
    );
  }

  testWidgets('both kinds of a question look the same', (tester) async {
    TextStyle? style;
    Size? frame;
    for (final confirms in [false, true]) {
      await show(tester, _asked('Short', confirms: confirms));
      expect(find.text('Show More'), findsNothing);
      final shown = tester.widget<Text>(find.text('Go on?')).style;
      final size = tester.getSize(find.byType(ManagementRoomCard));
      expect(shown, style ?? shown);
      expect(size.width, frame?.width ?? size.width);
      (style, frame) = (shown, size);
    }
    // What it changes is written like the details.
    final notes = find.byType(ManagementRoomCardNote);
    expect(notes, findsNWidgets(2));
  });
}
