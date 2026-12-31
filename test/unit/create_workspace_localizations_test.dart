import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _sources = <String>[
  'No Git projects yet',
  'Linked workspaces require a Git project. Add one to get started.',
  'Loading source branches',
  'Search existing branches',
  'Search source branches',
  'e.g. main',
  'e.g. feature/terminal-tabs',
  'Existing branch is required',
  'Source branch is required',
  'New branch name is required',
  'Branch "topic" does not exist',
  'Branch "topic" already exists',
  'Status Hooks',
  'Managed hooks let terminal tabs show agent state.',
  'Use an Alera-managed Codex runtime home with status hooks.',
  'Use an Alera-managed Claude Code config with status hooks.',
];

void main() {
  test('the new workspace dialog and Status Hooks are translated', () {
    for (final locale in const [
      Locale('zh', 'TW'),
      Locale('zh', 'CN'),
      Locale('ja', 'JP'),
    ]) {
      final localizations = AleraLocalizations(locale);
      for (final source in _sources) {
        expect(
          localizations.translate(source),
          isNot(source),
          reason: '$locale $source',
        );
      }
      expect(
        localizations.translate('Branch "topic" already exists'),
        contains('topic'),
      );
    }
  });
}
