import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';

String externalTime(BuildContext context, DateTime? time) {
  if (time == null) return context.tr('Never');
  final local = time.toLocal();
  String two(int value) => value.toString().padLeft(2, '0');
  return '${local.year}-${two(local.month)}-${two(local.day)} '
      '${two(local.hour)}:${two(local.minute)}';
}

final RegExp _secretFiles = RegExp(
  r'^(.*): version control holds keys or credentials: (.*)$',
  dotAll: true,
);
final RegExp _noRepository = RegExp(r'^(.*): not a readable git repository\.$');

/// The Host says why in English. The known reasons are translated.
String externalReason(BuildContext context, String reason) {
  if (_secretFiles.firstMatch(reason) case final match?) {
    return context.trTemplate(
      'Version control holds keys or credentials: {files}',
      <String, String>{'files': match.group(2)!},
    );
  }
  if (_noRepository.hasMatch(reason)) {
    return context.tr('This folder is not a readable git repository.');
  }
  return context.tr(reason);
}

/// A tool of an external Agent, as the audit names it.
String externalToolName(String tool) => switch (tool) {
  'work_list' => 'List Work',
  'work_claim' => 'Claim Work',
  'work_progress' => 'Report Progress',
  'work_ask' => 'Ask A Question',
  'work_report' => 'Report Result',
  'list_files' => 'List Files',
  'read_file' => 'Read File',
  'search_text' => 'Search Text',
  'apply_patch' => 'Change Files',
  'diff' => 'View Changes',
  'commit' => 'Commit',
  _ => tool,
};
