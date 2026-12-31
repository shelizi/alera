import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_close_question.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('only what a confirmation card sent is translated', (
    tester,
  ) async {
    late BuildContext built;
    await tester.pumpWidget(
      ManagementLocaleScope(
        locale: const Locale('zh', 'TW'),
        child: Builder(
          builder: (context) {
            built = context;
            return const SizedBox();
          },
        ),
      ),
    );
    final asked = ManagementRoomMessage.fromJson({
      'sequence': 1,
      'id': 'asked',
      'projectId': '',
      'author': 'bot',
      'text': 'Go?',
      'question': {
        'open': false,
        'items': [
          {
            'question': 'Go?',
            'multiple': false,
            'options': [
              {'label': 'Agree'},
              {'label': "Don't"},
            ],
          },
        ],
        'confirm': {'affects': 'the branch'},
        'answers': [
          [1],
        ],
        'answeredBy': {'id': 'sent'},
      },
    })!;
    String? shown(String? id, String text) =>
        managementCardChoiceWords(built, [asked], id, text);
    expect(shown('sent', "Don't"), '不要');
    expect(shown('typed', "Don't"), isNull);
    expect(shown('sent', "Don't, wait."), isNull);
    expect(shown(null, 'Agree'), isNull);
  });
}
