import 'dart:io';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_status/domain/agent_context_overview.dart';
import 'package:alera/src/features/workbench/application/global_agent_live_projection.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _folder = 'lib/src/features/workbench/presentation';

/// Causes for the log, which nobody sees on the page.
const _notShown = {
  'History reply failed source validation',
  'History reply too large',
  'Invalid history message',
  'Invalid history cursor',
  'Unverified Host lookup response',
  'Saved Tab identity changed',
  'Saved Tab could not be selected',
};

void main() {
  final languages = supportedAleraLocales.where(
    (locale) => locale != const Locale('en'),
  );

  test('every column of the board is translated', () {
    for (final locale in languages) {
      for (final group in GlobalAgentDashboardGroup.values) {
        expect(
          AleraLocalizations(locale).translate(group.label),
          isNot(group.label),
          reason: '$locale',
        );
      }
    }
  });

  test('every kind of the timeline is translated', () {
    for (final kind in ['goal', 'instruction', 'report', 'later kind']) {
      final label = AgentContextMilestone(
        kind: kind,
        text: '',
        at: DateTime.utc(2026),
      ).label;
      for (final locale in languages) {
        expect(
          AleraLocalizations(locale).translate(label),
          isNot(label),
          reason: '$locale',
        );
      }
    }
  });

  // Reads the sources, so a new sentence cannot be forgotten.
  for (final file in [
    'global_agent_dashboard_dialog.dart',
    'global_agent_inspector_dialog.dart',
    'global_agent_launch_dialog.dart',
    'global_agent_history_panel.dart',
    'workspace_agent_context_panel.dart',
  ]) {
    test('every sentence of $file is translated', () {
      final source = File('$_folder/$file').readAsStringSync();
      final sentences = RegExp(r"(?:'(?:[^'\\\n]|\\.)*'\s*)+");
      final part = RegExp(r"'((?:[^'\\\n]|\\.)*)'");
      final missing = <String>{};
      for (final line in sentences.allMatches(
        source.replaceAll(RegExp(r'^\s*//.*$', multiLine: true), ''),
      )) {
        final words = part.allMatches(line[0]!).map((it) => it[1]).join();
        if (!RegExp(r'^[A-Z{][^$]* ').hasMatch(words) ||
            _notShown.contains(words)) {
          continue;
        }
        for (final locale in languages) {
          if (AleraLocalizations(locale).translate(words) == words) {
            missing.add('$locale: $words');
          }
        }
      }
      expect(missing, isEmpty);
      // A label that is drawn as it is stays English.
      expect(
        RegExp(r"(?:Text\(|(?:tooltip|hintText|message|label):)\s*'[A-Z]")
            .allMatches(source)
            .map((match) => match[0]),
        isEmpty,
      );
    });
  }
}
