import 'package:alera_management_ui/src/management_host_reason.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:alera_management_ui/src/management_model_problem.dart';
import 'package:alera_management_ui/src/management_strings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const _taiwan = Locale('zh', 'TW');

void main() {
  test('the longer sentence is matched first, with all its names', () {
    final (template, said) = managementModelProblem(
      'Codex does not offer the model a/b-1.2. It offers: x, y.',
    )!;
    expect(template, endsWith('It offers: {models}.'));
    expect(said, {'agent': 'Codex', 'model': 'a/b-1.2', 'models': 'x, y'});
    expect(
      managementModelProblem('Codex does not offer the model gpt-5.5.')!.$1,
      '{agent} does not offer the model {model}.',
    );
    expect(managementModelProblem('The transfer failed.'), isNull);
  });

  test('a model with a slash is shown and translated', () {
    const text = 'The model a /b has no thinking levels to choose from.';
    expect(managementHostReason(StateError(text)), text);
    expect(managementTranslate(_taiwan, text), '模型 a /b 沒有可選的思考程度。');
  });

  test('every sentence is translated with the names it holds', () {
    final names = RegExp(r'\{[a-z]+\}');
    for (final template in managementModelProblems) {
      final wanted = names.allMatches(template).map((it) => it[0]).toSet();
      expect(managementStrings[template], hasLength(3), reason: template);
      for (final translated in managementStrings[template]!) {
        expect(
          names.allMatches(translated).map((it) => it[0]).toSet(),
          wanted,
          reason: template,
        );
      }
    }
  });
}
