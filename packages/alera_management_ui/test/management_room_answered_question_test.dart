import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_colors.dart';
import 'package:alera_management_ui/src/management_main_button.dart';
import 'package:alera_management_ui/src/management_room_card.dart';
import 'package:alera_management_ui/src/management_room_question.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementRoomQuestions _asked(
  Map<String, Object?> more, {
  bool confirms = false,
  bool several = false,
}) => ManagementRoomQuestions.fromJson({
  'open': false,
  'answers': null,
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
    if (several)
      {
        'question': 'Which tests?',
        'multiple': true,
        'options': [
          {'label': 'Unit', 'description': ''},
          {'label': 'Window', 'description': ''},
        ],
      },
  ],
  ...more,
})!;

Finder _choice(int at) => find.byKey(ValueKey('management-room-choice-0-$at'));
Finder _within(Finder card, Finder what) =>
    find.descendant(of: card, matching: what);
final _status = find.text('You answered');

void main() {
  Future<void> show(
    WidgetTester tester,
    ManagementRoomQuestions asked, {
    bool touch = false,
    ManagementRoomChoices? choices,
    void Function(String id)? onShowAnswer,
    Widget? cardAnswer,
  }) => tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: SizedBox(
            width: 320,
            child: ManagementRoomQuestionCard(
              key: UniqueKey(),
              asked: asked,
              choices: choices ?? ManagementRoomChoices(asked.items.length),
              ownAnswers: true,
              onAnswer: (_, _) async => fail('it is settled'),
              onDismiss: (_) async => fail('it is settled'),
              onShowAnswer: onShowAnswer,
              cardAnswer: cardAnswer,
              touch: touch,
            ),
          ),
        ),
      ),
    ),
  );
  Color? tint(WidgetTester tester) =>
      tester.widget<ManagementRoomCard>(find.byType(ManagementRoomCard)).tint;

  for (final touch in [false, true]) {
    for (final chosen in [0, 1]) {
      testWidgets(
        'a confirmation keeps its buttons, chosen: $chosen, touch: $touch',
        (tester) async {
          final asked = _asked({
            'answers': [
              [chosen],
            ],
          }, confirms: true);
          await show(tester, asked, touch: touch);
          expect(_status, findsOne);
          expect(tint(tester), ManagementColors.done);
          final button = find.byType(ManagementMainButton);
          final tick = find.byIcon(Icons.check);
          expect(_within(_choice(chosen), button), findsOne);
          expect(_within(_choice(chosen), tick), findsOne);
          expect(
            _within(_choice(1 - chosen), find.byType(OutlinedButton)),
            findsOne,
          );
          expect(tick, findsOne);
          expect(find.byIcon(Icons.radio_button_unchecked), findsNothing);
          expect(find.textContaining('Everyone gets it.'), findsOne);
          for (final at in [0, 1]) {
            await tester.tap(_choice(at), warnIfMissed: false);
          }
          expect(tester.takeException(), isNull);
        },
      );
    }
  }

  testWidgets('own words show with the buttons of a confirmation', (
    tester,
  ) async {
    final asked = _asked({
      'answers': [<int>[]],
      'own': ['Tomorrow'],
    }, confirms: true);
    await show(tester, asked);
    expect(_status, findsOne);
    expect(find.text('Tomorrow'), findsOne);
    expect(find.text('Your Own Answer'), findsOne);
    expect(find.byType(OutlinedButton), findsNWidgets(2));
    expect(find.byType(ManagementMainButton), findsNothing);
  });

  testWidgets('a choice has a tick and the others are faded', (tester) async {
    await show(
      tester,
      _asked({
        'answers': [
          [1],
        ],
      }),
    );
    expect(_status, findsOne);
    expect(_within(_choice(1), find.byIcon(Icons.check_circle)), findsOne);
    Finder faded(int at) => find.ancestor(
      of: _choice(at),
      matching: find.byWidgetPredicate(
        (widget) => widget is Opacity && widget.opacity < 1,
      ),
    );
    expect(faded(0), findsOne);
    expect(faded(1), findsNothing);
    expect(find.text('Choose one'), findsNothing);
  });

  testWidgets('each of several answers has a tick', (tester) async {
    final asked = _asked({
      'answers': [
        [0],
        [0, 1],
      ],
      'own': [null, 'By hand'],
    }, several: true);
    await show(tester, asked);
    expect(_status, findsOne);
    for (final (at, words) in [
      'Agree',
      'Unit, Window, Other: By hand',
    ].indexed) {
      final answer = find.byKey(ValueKey('management-room-answer-$at'));
      expect(_within(answer, find.text(words)), findsOne);
      expect(_within(answer, find.byIcon(Icons.check_circle)), findsOne);
    }
  });

  final reply = find.byKey(const Key('management-room-answered-by'));
  for (final (confirms, several, touch) in [
    (false, false, false),
    (true, false, false),
    (true, false, true),
    (false, true, true),
  ]) {
    testWidgets(
      'an answer in words is one too, $confirms, $several, touch: $touch',
      (tester) async {
        final went = <String>[];
        final asked = _asked(
          {
            'answeredBy': {'id': 'reply', 'text': 'After lunch'},
          },
          confirms: confirms,
          several: several,
        );
        // Marked before the user wrote instead. That is no answer.
        final choices = ManagementRoomChoices(asked.items.length);
        choices.chosen.first.add(0);
        await show(
          tester,
          asked,
          touch: touch,
          choices: choices,
          onShowAnswer: went.add,
        );
        expect(_status, findsOne);
        expect(tint(tester), ManagementColors.done);
        expect(_within(reply, find.text('After lunch')), findsOne);
        // One for the status and one for the message, none for a choice.
        expect(find.byIcon(Icons.check_circle), findsNWidgets(2));
        expect(find.byIcon(Icons.check), findsNothing);
        expect(find.byType(ManagementMainButton), findsNothing);
        if (several) expect(find.text('Agree'), findsNothing);
        await tester.tap(reply);
        expect(went, ['reply']);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('a deleted answer has nothing to go to', (tester) async {
    final by = {
      'answeredBy': {'id': 'reply'},
    };
    await show(tester, _asked(by), onShowAnswer: (_) {});
    expect(_status, findsOne);
    expect(reply, findsNothing);
    // Only files were sent.
    by['answeredBy']!['text'] = '';
    await show(tester, _asked(by), onShowAnswer: (_) {});
    expect(_within(reply, find.text('Your Own Answer')), findsOne);
  });

  testWidgets('a card answer stays in the question card', (tester) async {
    final asked = _asked({
      'answers': [
        [0],
      ],
      'answeredBy': {'id': 'card-answer'},
    });
    expect(asked.cardAnswerId, 'card-answer');
    await show(
      tester,
      asked,
      cardAnswer: const Text('You · 12:03', key: Key('card-answer-message')),
    );
    expect(_status, findsOne);
    expect(find.byKey(const Key('card-answer-message')), findsOne);
    expect(reply, findsNothing);
    expect(find.text('Agree'), findsOne);
  });

  test('only the card message ID is identified as part of the card', () {
    final asked = ManagementRoomMessage.fromJson({
      'sequence': 1,
      'id': 'asked',
      'projectId': 'app',
      'author': 'bot',
      'authorName': 'Scout',
      'text': 'Which?',
      'question': {
        'open': false,
        'items': [
          {
            'question': 'Which?',
            'multiple': false,
            'options': [
              {'label': 'Agree'},
              {'label': 'No'},
            ],
          },
        ],
        'answers': [
          [0],
        ],
        'answeredBy': {'id': 'card-answer'},
      },
    })!;
    final reply = ManagementRoomMessage.fromJson({
      'sequence': 2,
      'id': 'external-reply',
      'projectId': 'app',
      'author': 'user',
      'authorName': 'You',
      'text': 'Agree, and I will send the notes.',
      'replyTo': 'asked',
    })!;

    expect(
      managementRoomQuestionForCardAnswer([asked, reply], 'card-answer')?.id,
      'asked',
    );
    expect(
      managementRoomQuestionForCardAnswer([asked, reply], reply.id),
      isNull,
    );
    expect(
      managementRoomQuestionForCardAnswer([reply], reply.id),
      isNull,
    );
  });

  for (final confirms in [false, true]) {
    testWidgets('one without an answer says why, confirms: $confirms', (
      tester,
    ) async {
      final icons = <IconData>{};
      for (final (how, words, icon) in [
        ('withdrawn', 'Withdrawn by Scout: Already done', Icons.undo),
        ('notNeeded', 'Marked as not needed', Icons.block),
        ('replaced', 'Asked again in a newer message', Icons.refresh),
        (null, 'This question is closed.', Icons.lock_outline),
      ]) {
        final ended = {'how': how, 'by': 'Scout', 'reason': 'Already done'};
        await show(
          tester,
          _asked({if (how != null) 'ended': ended}, confirms: confirms),
        );
        expect(find.text(words), findsOne);
        expect(find.byIcon(icon), findsOne);
        expect(_status, findsNothing);
        expect(tint(tester), isNull);
        for (final tick in [Icons.check, Icons.check_circle]) {
          expect(find.byIcon(tick), findsNothing);
        }
        expect(
          find.byType(OutlinedButton),
          confirms ? findsNWidgets(2) : findsNothing,
        );
        icons.add(icon);
      }
      expect(icons, hasLength(4));
    });
  }

  testWidgets('what still waits has no such line', (tester) async {
    await show(tester, _asked({'open': true}, confirms: true));
    expect(_status, findsNothing);
    expect(tint(tester), isNull);
    expect(find.byKey(const Key('management-room-agree')), findsOne);
  });
}
