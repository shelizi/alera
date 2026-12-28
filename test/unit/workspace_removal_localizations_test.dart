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
      'Also Delete Local Branch',
      'Remove with Branch',
      'Delete Unmerged Branch?',
      'This branch was not created together with the worktree.',
      'Nothing has been closed or deleted yet. Cancel keeps everything as it is.',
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
      'The local branch "{branch}" is deleted too. Branches on a remote stay.':
          'branch',
      'Alera cannot tell whether branch "{branch}" is merged. Commits that exist only there are lost when it is deleted.':
          'branch',
      'Commits of branch "{branch}" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.':
          'branch',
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

  test('a refusal to delete the branch keeps its name and path', () {
    const reason =
        'Branch "feat/x" is also used by another worktree (C:/work (2)/x). '
        'Keep it, then remove the worktree again.';
    for (final locale in locales) {
      final shown = AleraLocalizations(locale)
          .translateWorkspaceRemovalReason(reason);
      expect(shown, contains('feat/x'));
      expect(shown, contains('C:/work (2)/x'));
      expect(shown, isNot(contains('another worktree')));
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
