import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:flutter/services.dart';

const mobileWorkspaceIndentSize = defaultMobileEditorTabSize;

/// Returns the exact UTF-16 start of a 1-based logical line.
int? mobileWorkspaceLineOffset(MobileWorkspaceLineIndex index, int line) =>
    line < 1 || line > index.starts.length ? null : index.starts[line - 1];

bool mobileWorkspaceEditorComposing(TextEditingValue value) =>
    value.isComposingRangeValid && !value.composing.isCollapsed;

typedef _IndentEdit = ({int start, int end, String replacement});

bool _safeBoundary(String text, int offset) {
  if (offset < 0 || offset > text.length) return false;
  if (offset == 0 || offset == text.length) return true;
  final left = text.codeUnitAt(offset - 1);
  final right = text.codeUnitAt(offset);
  return !(left == 13 && right == 10) &&
      !(left >= 0xd800 && left <= 0xdbff && right >= 0xdc00 && right <= 0xdfff);
}

/// Indents a selected logical line range (excluding the next line if the
/// selection ends at its start), or inserts spaces to the next tab stop for a
/// collapsed caret. Outdent removes only leading whitespace, up to one tab
/// stop. Never splits a CRLF or supplementary character or changes an active
/// IME composition. Returns null when no mutation is needed.
TextEditingValue? indentMobileWorkspaceDraft(
  TextEditingValue value, {
  required bool outdent,
  int tabSize = mobileWorkspaceIndentSize,
  int maxBytes = maxMobileWorkspaceTextEditBytes,
}) {
  final widthPerTab = normalizeMobileEditorTabSize(tabSize);
  final selection = value.selection;
  final text = value.text;
  if (!selection.isValid ||
      !_safeBoundary(text, selection.baseOffset) ||
      !_safeBoundary(text, selection.extentOffset) ||
      mobileWorkspaceEditorComposing(value)) {
    return null;
  }

  final index = MobileWorkspaceLineIndex(text);
  final first = index.lineAt(selection.start);
  var last = index.lineAt(selection.end);
  if (!selection.isCollapsed &&
      last > first &&
      selection.end == index.starts[last]) {
    last--;
  }

  final edits = <_IndentEdit>[];
  if (!outdent && selection.isCollapsed) {
    final caret = selection.extentOffset;
    var column = 0;
    for (var i = index.starts[first]; i < caret; i++) {
      final char = text.codeUnitAt(i);
      if (char == 9) {
        column += widthPerTab - column % widthPerTab;
      } else if (char < 0xdc00 || char > 0xdfff) {
        column++;
      }
    }
    final width = widthPerTab - column % widthPerTab;
    edits.add((start: caret, end: caret, replacement: ' ' * width));
  } else {
    for (var line = first; line <= last; line++) {
      final start = index.starts[line];
      if (!outdent) {
        edits.add((start: start, end: start, replacement: ' ' * widthPerTab));
        continue;
      }
      var end = start;
      while (end < text.length && end - start < widthPerTab) {
        final char = text.codeUnitAt(end);
        if (char == 32) {
          end++;
        } else if (char == 9) {
          end++;
          break;
        } else {
          break;
        }
      }
      if (end > start) {
        edits.add((start: start, end: end, replacement: ''));
      }
    }
  }
  if (edits.isEmpty) return null;

  // Each edit touches only ASCII spaces/tabs, so the byte delta is exact.
  final delta = edits.fold<int>(
    0,
    (sum, edit) => sum + edit.replacement.length - (edit.end - edit.start),
  );
  if (utf8.encode(text).length + delta > maxBytes) {
    throw const FormatException(
      'Indentation would exceed the 256 KiB edit limit.',
    );
  }

  final output = StringBuffer();
  var cursor = 0;
  for (final edit in edits) {
    output.write(text.substring(cursor, edit.start));
    output.write(edit.replacement);
    cursor = edit.end;
  }
  output.write(text.substring(cursor));

  int mapOffset(int offset) {
    var shift = 0;
    for (final edit in edits) {
      if (offset < edit.start) break;
      if (offset < edit.end) {
        return edit.start + shift + edit.replacement.length;
      }
      shift += edit.replacement.length - (edit.end - edit.start);
    }
    return offset + shift;
  }

  return TextEditingValue(
    text: output.toString(),
    selection: selection.copyWith(
      baseOffset: mapOffset(selection.baseOffset),
      extentOffset: mapOffset(selection.extentOffset),
    ),
  );
}
