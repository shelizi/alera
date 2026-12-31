import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('source control, the editor menu and Ask AI are translated', () {
    final languages = supportedAleraLocales.where(
      (locale) => locale != const Locale('en'),
    );
    const words = [
      'Message',
      'Changes',
      'Staged changes',
      'Unstaged changes',
      'Untracked changes',
      'No changes',
      'No files match the current filter',
      'Other Branches',
      'Cut',
      'Copy',
      'Paste',
      'Select All',
      'The active session checkpoints automatically.',
      'Management Agent did not become ready',
      'Choose a management Agent.',
      'Too many archived editor assistant conversations.',
    ];
    for (final locale in languages) {
      for (final source in words) {
        expect(
          AleraLocalizations(locale).translate(source),
          isNot(source),
          reason: '$locale $source',
        );
      }
    }
  });
}
