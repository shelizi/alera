import 'dart:io';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/localization/web_strings.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';
import 'package:alera_web/src/features/workbench/domain/merged_branches.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';
import 'package:alera_web/src/features/workbench/presentation/agents_page.dart';
import 'package:alera_web/src/features/workbench/presentation/file_menus.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const _taiwan = Locale.fromSubtags(
  languageCode: 'zh',
  scriptCode: 'Hant',
  countryCode: 'TW',
);

/// Words that stay the same in every language.
const _untranslated = {
  'Fetch', 'Pull', 'Push', 'Rebase', 'Commit', 'Commits', 'Soft', 'Mixed',
  'Hard', 'Cherry-Pick', 'Bots', 'Pull Requests', //
};

bool _isTranslated(String source) =>
    _untranslated.contains(source) ||
    webStrings.containsKey(source) ||
    translateWeb(_taiwan, source) != source;

void main() {
  test('every text has three translations with the same placeholders', () {
    final placeholder = RegExp(r'\{\w+\}');
    Set<String?> names(String text) =>
        placeholder.allMatches(text).map((match) => match[0]).toSet();
    for (final MapEntry(key: source, value: translations)
        in webStrings.entries) {
      expect(translations, hasLength(3), reason: source);
      for (final text in translations) {
        expect(text, isNotEmpty, reason: source);
        expect(names(text), names(source), reason: source);
      }
    }
  });

  test('every label in the sources is translated', () {
    final label = RegExp(
      r"(?:\bTr\(|\.tr\(|LocalizedError\(|StateError\(|(?:label|title|action|"
      r"tooltip|hintText|message|labelText):)\s*"
      r"((?:'(?:[^'\\$\n]|\\.)*'\s*)+)[,)\n]",
    );
    final part = RegExp(r"'((?:[^'\\]|\\.)*)'");
    final missing = <String>{};
    for (final file in Directory('lib').listSync(recursive: true)) {
      if (file is! File ||
          !file.path.endsWith('.dart') ||
          file.path.endsWith('.g.dart') ||
          file.path.contains('web_strings')) {
        continue;
      }
      for (final match in label.allMatches(file.readAsStringSync())) {
        final source = part
            .allMatches(match[1]!)
            .map((piece) => piece[1])
            .join()
            .replaceAll(r"\'", "'")
            .replaceAll(r'\n', '\n');
        if (RegExp('[A-Za-z]{2}').hasMatch(source) &&
            !source.startsWith('https://') &&
            source != 'Alera Web' &&
            !_isTranslated(source)) {
          missing.add(source);
        }
      }
    }
    expect(missing, isEmpty);
  });

  test('every label of a list of choices is translated', () {
    final labels = [
      for (final value in WorkbenchCommand.values) value.label,
      for (final value in WorkbenchPanel.values) value.label,
      for (final value in SourceControlAction.values) value.label,
      for (final value in DiffWhitespace.values) value.label,
      for (final value in PaneSide.values) value.label,
      for (final value in MergedBranches.values) value.label,
      for (final value in FileAction.values) value.label,
      for (final value in SidebarAgentState.values) value.label,
      for (final value in MobileAgentFeedGroup.values) value.label,
      for (final value in MobileGitDiffArea.values) value.label,
      MobileAppLanguage.system.nativeName,
      '${const HostUnreachableException()}',
      '${const RuntimeConnectionLost()}',
      '${const RuntimeConnectionReplaced()}',
      ageLabel(DateTime.now().microsecondsSinceEpoch, DateTime.now()),
      for (final noun in ['project', 'tag']) ...[
        'Add $noun…',
        'No ${noun}s match "{query}"',
        'All ${noun}s selected',
        'No ${noun}s yet',
      ],
      for (final of in ['', ' All', ' Folder'])
        for (final action in ['Stage', 'Unstage', 'Discard']) '$action$of',
    ];
    expect(labels.where((label) => !_isTranslated(label)), isEmpty);
  });

  test('values are filled in once and never read as a template', () {
    expect(
      translateWeb(_taiwan, 'Switch to {branch}?', {'branch': '{branch}'}),
      '要切換到 {branch} 嗎？',
    );
    expect(translateWeb(const Locale('en'), 'Fetch'), 'Fetch');
    expect(
      translateWeb(const Locale('ja'), 'Name of a user'),
      'Name of a user',
    );
  });

  test('the language follows the browser unless one was chosen', () {
    const french = Locale('fr');
    expect(resolveWebLocale(.system, [french, _taiwan]).languageCode, 'zh');
    expect(resolveWebLocale(.system, [french]).languageCode, 'en');
    expect(resolveWebLocale(.japanese, [_taiwan]).languageCode, 'ja');
  });
}
