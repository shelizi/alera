import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_search.dart';

class const MobileWorkspaceTextReplacement({
  required final String text,
  required final int count,
  required final int caretOffset,
});

/// Replaces non-overlapping literal matches in the original draft. All
/// operations are local; the caller retains the original Host SHA-256.
/// A capped search must never silently perform a partial Replace All.
MobileWorkspaceTextReplacement replaceMobileWorkspaceText(
  String text,
  String query,
  String replacement, {
  bool caseSensitive = false,
  int? matchIndex,
  int maxBytes = maxMobileWorkspaceTextEditBytes,
}) {
  final result = searchMobileWorkspaceText(
    text,
    query,
    caseSensitive: caseSensitive,
  );
  if (result.hits.isEmpty) {
    return MobileWorkspaceTextReplacement(text: text, count: 0, caretOffset: 0);
  }
  if (matchIndex == null && result.limited) {
    throw const FormatException('Too many matches. Refine the search first.');
  }
  if (matchIndex != null &&
      (matchIndex < 0 || matchIndex >= result.hits.length)) {
    throw const FormatException('The selected match changed. Search again.');
  }
  final hits = matchIndex == null ? result.hits : [result.hits[matchIndex]];
  final replacementBytes = utf8.encode(replacement).length;
  var bytes = utf8.encode(text).length;
  for (final hit in hits) {
    bytes +=
        replacementBytes -
        utf8.encode(text.substring(hit.start, hit.end)).length;
  }
  // Compute the exact UTF-8 output budget before expanding the draft.
  if (bytes > maxBytes) {
    throw const FormatException(
      'Replacement would exceed the 256 KiB edit limit.',
    );
  }
  final output = StringBuffer();
  var offset = 0;
  var caret = 0;
  for (final hit in hits) {
    output.write(text.substring(offset, hit.start));
    output.write(replacement);
    caret = output.length;
    offset = hit.end;
  }
  output.write(text.substring(offset));
  return MobileWorkspaceTextReplacement(
    text: output.toString(),
    count: hits.length,
    caretOffset: caret,
  );
}
