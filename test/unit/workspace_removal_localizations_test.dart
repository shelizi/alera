import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const locales = <Locale>[
    Locale('zh', 'TW'),
    Locale('zh', 'CN'),
    Locale('ja', 'JP'),
  ];

  test('workspace removal text is translated in every language', () {
    const texts = <String>[
      'Remove Workspace?',
      'Clean Up Workspace?',
      'Remove Worktree',
      'Cleanup Unavailable',
      'Workspace removed',
      'All tabs will close and running terminals, agents, and their child processes will stop. Unsaved edits will be lost. If removal fails, stopped sessions will not restart automatically.',
      'This directory is outside Alera-managed storage. Confirm its permanent deletion.',
      ...workspaceRemovalReasons,
    ];
    for (final locale in locales) {
      for (final text in texts) {
        expect(
          AleraLocalizations(locale).translate(text),
          isNot(text),
          reason: '$locale: $text',
        );
      }
    }
  });

  test('names stay as they are inside the translated sentences', () {
    const templates = <String, String>{
      'This permanently deletes the worktree folder of "{name}", including uncommitted changes and files ignored by Git.':
          'name',
      'It also deletes the local branch "{branch}", even if its commits are not merged or pushed.':
          'branch',
      'The branch "{branch}" and its commits are kept.': 'branch',
      'External Git worktree: {path}': 'path',
      'Last activity: {time}.': 'time',
    };
    for (final locale in locales) {
      for (final MapEntry(key: source, value: name) in templates.entries) {
        final shown = AleraLocalizations(locale)
            .translateTemplate(source, <String, String>{name: 'feat/{x}'});
        expect(shown, contains('feat/{x}'));
        expect(shown, isNot(source.replaceAll('{$name}', 'feat/{x}')));
      }
    }
  });
}
