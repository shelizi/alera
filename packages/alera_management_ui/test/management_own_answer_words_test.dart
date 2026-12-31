import 'package:alera_management_ui/src/management_close_question.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('an own answer is named in the language of the app', (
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
    String shown(String text) => managementOwnAnswerWords(built, text);
    expect(shown('Other (typed by the user): DuckDB'), '其他: DuckDB');
    expect(shown('Which? A, Other (typed by the user): B'), 'Which? A, 其他: B');
    const cited = "it says 'Other (typed by the user): '";
    expect(shown(cited), cited);

    const answer = 'Which? Other (typed by the user): DuckDB';
    List<String> marked(List<(int, int)> matches) {
      final found = managementOwnAnswerSearch(built, answer, matches);
      final runes = found.text.runes.toList();
      return [
        for (final (start, end) in found.matches)
          String.fromCharCodes(runes.sublist(start, end)),
      ];
    }

    // Before, inside and after what is replaced.
    expect(marked([(0, 5), (23, 27), (34, 40)]), ['Which', '其他', 'DuckDB']);
    expect(marked([(7, 12)]), ['其他']);
  });
}
