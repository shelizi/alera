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
      'This permanently deletes the worktree folder of "{name}", including files ignored by Git. A worktree with uncommitted or untracked files is not deleted.':
          'name',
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

  test('a refusal says how many files are unsaved, also inside an error', () {
    const reason =
        'Bad state: Worktree has uncommitted or untracked files (12). '
        'Commit or discard them, then remove it again.';
    expect(
      const AleraLocalizations(Locale('en'))
          .translateWorkspaceRemovalReason(reason),
      reason,
    );
    for (final locale in locales) {
      final shown = AleraLocalizations(locale)
          .translateWorkspaceRemovalReason(reason);
      expect(shown, startsWith('Bad state: '));
      expect(shown, contains(' 12 '));
      expect(shown, isNot(contains('uncommitted')));
    }
  });
}
