import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_question.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementRoomQuestions _asked({String? sent}) =>
    ManagementRoomQuestions.fromJson({
      'open': sent == null,
      'confirm': {'affects': 'The Agent goes on.'},
      if (sent != null)
        'answers': [
          [0],
        ],
      'items': [
        {
          'question': 'Send it to the Agent?',
          'options': [
            {'label': 'Agree'},
            {'label': "Don't"},
          ],
        },
      ],
      'agent': {
        'projectId': 'p',
        'projectName': 'Alera',
        'workspaceId': 'w',
        'workspaceName': 'main',
        'tabId': 't',
        'title': 'LineAI',
        'send': 'Yes, go on with the second plan.',
        if (sent != null)
          'sent': {'at': '2027-01-02T10:00:00Z', 'by': 'Phone', 'state': sent},
      },
    })!;

Widget _card(
  ManagementRoomQuestions asked, {
  Future<bool> Function()? send,
  Future<bool> Function(List<List<int>>, List<String?>)? answer,
  VoidCallback? terminal,
}) => MaterialApp(
  home: Scaffold(
    body: SingleChildScrollView(
      child: ManagementRoomQuestionCard(
        asked: asked,
        choices: ManagementRoomChoices(1),
        onAnswer: answer,
        onSendToAgent: send,
        onOpenTerminal: terminal,
      ),
    ),
  ),
);

void main() {
  testWidgets('shows the words in full and sends them only by Send', (
    tester,
  ) async {
    var sends = 0;
    var opened = 0;
    final answers = <List<List<int>>>[];
    await tester.pumpWidget(
      _card(
        _asked(),
        send: () async {
          sends++;
          return false;
        },
        answer: (choices, own) async {
          answers.add(choices);
          return true;
        },
        terminal: () => opened++,
      ),
    );
    expect(find.text('Yes, go on with the second plan.'), findsOneWidget);
    expect(find.text('Send to Agent'), findsOneWidget);
    expect(find.text("Don't Send"), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-room-open-terminal')));
    expect((opened, sends), (1, 0));
    await tester.tap(find.byKey(const Key('management-room-agree')));
    await tester.pump();
    expect(sends, 1);
    expect(answers, isEmpty);
    await tester.tap(find.byKey(const Key('management-room-refuse')));
    await tester.pump();
    expect(sends, 1);
    expect(answers.single, [
      [1],
    ]);
  });

  testWidgets('says only that the words were sent', (tester) async {
    await tester.pumpWidget(_card(_asked(sent: 'sent')));
    expect(find.text('Sent'), findsWidgets);
    expect(find.textContaining('Succe'), findsNothing);
    expect(find.textContaining('Done'), findsNothing);
  });

  test('empty words make no card that sends', () {
    final asked = ManagementRoomQuestions.fromJson({
      'items': <Object?>[],
      'agent': {'projectId': 'p', 'workspaceId': 'w', 'tabId': 't', 'send': ''},
    });
    expect(asked?.agent?.send, isNull);
  });

  test('a card whose Agent cannot be shown is not offered', () {
    expect(
      ManagementRoomQuestions.fromJson({
        'items': <Object?>[],
        'agent': {'send': 'words'},
      }),
      isNull,
    );
  });
}
