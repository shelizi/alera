import 'package:flutter/services.dart';

/// A path as plain text for a prompt. This is prose for an Agent, not a shell
/// command, so nothing is escaped.
String managementPathText(String path) {
  if (!path.contains(RegExp(r'\s'))) return path;
  return path.contains('`') ? '"$path"' : '`$path`';
}

/// Puts [paths] at the caret of a draft and keeps everything already written.
TextEditingValue insertManagementPaths(
  TextEditingValue draft,
  Iterable<String> paths,
) {
  final inserted = [
    for (final path in paths)
      if (path.isNotEmpty) managementPathText(path),
  ].join(' ');
  if (inserted.isEmpty) return draft;
  final selection = draft.selection.isValid
      ? draft.selection
      : TextSelection.collapsed(offset: draft.text.length);
  final before = draft.text.substring(0, selection.start);
  final after = draft.text.substring(selection.end);
  final lead = before.isEmpty || RegExp(r'\s$').hasMatch(before) ? '' : ' ';
  final trail = RegExp(r'^\s').hasMatch(after) ? '' : ' ';
  final head = '$before$lead$inserted$trail';
  return TextEditingValue(
    text: '$head$after',
    selection: TextSelection.collapsed(offset: head.length),
  );
}
