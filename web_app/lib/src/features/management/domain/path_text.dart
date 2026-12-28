import 'package:flutter/services.dart';

/// A path as plain text for a prompt. This is prose for an Agent, not a shell
/// command, so nothing is escaped.
String pathForPrompt(String path) {
  if (!path.contains(RegExp(r'\s'))) return path;
  return path.contains('`') ? '"$path"' : '`$path`';
}

/// Puts [path] at the caret of a draft and keeps everything already written.
TextEditingValue insertPath(TextEditingValue draft, String path) {
  final selection = draft.selection.isValid
      ? draft.selection
      : TextSelection.collapsed(offset: draft.text.length);
  final before = draft.text.substring(0, selection.start);
  final after = draft.text.substring(selection.end);
  final lead = before.isEmpty || RegExp(r'\s$').hasMatch(before) ? '' : ' ';
  final trail = RegExp(r'^\s').hasMatch(after) ? '' : ' ';
  final head = '$before$lead${pathForPrompt(path)}$trail';
  return TextEditingValue(
    text: '$head$after',
    selection: TextSelection.collapsed(offset: head.length),
  );
}

/// [path] of the Host as a whole path. The files of a workspace are named
/// relative to its [root], and the Agent of a chat runs in another folder.
String wholePath(String? root, String path) {
  if (root == null || RegExp(r'^([/\\]|[A-Za-z]:)').hasMatch(path)) return path;
  final windows = RegExp(r'^([A-Za-z]:|\\)').hasMatch(root);
  final folder = root.replaceFirst(RegExp(r'[/\\]+$'), '');
  return windows ? '$folder\\${path.replaceAll('/', r'\')}' : '$folder/$path';
}
