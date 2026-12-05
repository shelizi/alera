import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/services.dart';

/// Match positions are 1-based UTF-16 line/column. Require the exact text
/// snapshot and returned match, not a nearby match in a changed file.
TextSelection? locateMobileWorkspaceContentHit(
  MobileWorkspaceTextPreview preview,
  MobileWorkspaceContentHit hit,
) {
  if (!preview.isText ||
      preview.truncated ||
      preview.relativePath != hit.relativePath ||
      crypto.sha256.convert(utf8.encode(preview.text)).toString() !=
          hit.textSha256) {
    return null;
  }
  final text = preview.text;
  final index = MobileWorkspaceLineIndex(text);
  if (hit.line < 1 ||
      hit.line > index.starts.length ||
      hit.column < 1 ||
      hit.matched.isEmpty) {
    return null;
  }
  final lineStart = index.starts[hit.line - 1];
  var lineEnd = hit.line < index.starts.length
      ? index.starts[hit.line] - 1
      : text.length;
  if (lineEnd > lineStart && text.codeUnitAt(lineEnd - 1) == 13) {
    lineEnd--;
  }
  final start = lineStart + hit.column - 1;
  final end = start + hit.matched.length;
  if (start > lineEnd ||
      end > lineEnd ||
      text.substring(start, end) != hit.matched) {
    return null;
  }
  return TextSelection(baseOffset: start, extentOffset: end);
}
