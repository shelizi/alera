import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_editor_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:flutter/services.dart';

bool _safeBoundary(String text, int offset) {
  if (offset < 0 || offset > text.length) return false;
  if (offset == 0 || offset == text.length) return true;
  final left = text.codeUnitAt(offset - 1);
  final right = text.codeUnitAt(offset);
  return !(left == 13 && right == 10) &&
      !(left >= 0xd800 && left <= 0xdbff && right >= 0xdc00 && right <= 0xdfff);
}

bool _validSelection(TextEditingValue value) =>
    value.selection.isValid &&
    _safeBoundary(value.text, value.selection.baseOffset) &&
    _safeBoundary(value.text, value.selection.extentOffset) &&
    !mobileWorkspaceEditorComposing(value);

/// Insert a newline with the exact leading whitespace of the current line.
TextEditingValue? newIndentedMobileWorkspaceLine(
  TextEditingValue value, {
  int maxBytes = maxMobileWorkspaceTextEditBytes,
}) {
  if (!_validSelection(value)) return null;
  final text = value.text;
  final selection = value.selection;
  final index = MobileWorkspaceLineIndex(text);
  final start = index.starts[index.lineAt(selection.start)];
  var indentEnd = start;
  while (indentEnd < selection.start &&
      (text.codeUnitAt(indentEnd) == 32 || text.codeUnitAt(indentEnd) == 9)) {
    indentEnd++;
  }
  var newline = text.indexOf('\n', selection.end);
  if (newline < 0 && start > 0) newline = start - 1;
  final eol = newline > 0 && text.codeUnitAt(newline - 1) == 13 ? '\r\n' : '\n';
  final replacement = eol + text.substring(start, indentEnd);
  final result = text.replaceRange(selection.start, selection.end, replacement);
  if (utf8.encode(result).length > maxBytes) {
    throw const FormatException(
      'New line would exceed the 256 KiB edit limit.',
    );
  }
  return TextEditingValue(
    text: result,
    selection: TextSelection.collapsed(
      offset: selection.start + replacement.length,
    ),
  );
}

typedef MobileCommentSyntax = ({String prefix, String? suffix});

MobileCommentSyntax? mobileWorkspaceCommentSyntax(String path) {
  final name = path.replaceAll('\\', '/').split('/').last.toLowerCase();
  final ext = name.substring(name.lastIndexOf('.') + 1);
  if (name == '.gitignore' || name == '.env' || ext == 'toml') {
    return (prefix: '#', suffix: null);
  }
  if (ext == 'json') return null;
  if (ext == 'jsonc') return (prefix: '//', suffix: null);
  final language = mobileWorkspaceSyntaxLanguage(path);
  const slash = {
    'c',
    'cpp',
    'csharp',
    'dart',
    'go',
    'java',
    'javascript',
    'typescript',
    'kotlin',
    'php',
    'rust',
    'swift',
    'gradle',
    'protobuf',
    'scss',
    'less',
  };
  const hash = {
    'bash',
    'cmake',
    'dockerfile',
    'makefile',
    'powershell',
    'properties',
    'python',
    'ruby',
    'yaml',
  };
  if (slash.contains(language)) return (prefix: '//', suffix: null);
  if (hash.contains(language)) return (prefix: '#', suffix: null);
  if (language == 'sql' || language == 'lua') {
    return (prefix: '--', suffix: null);
  }
  if (language == 'ini') return (prefix: ';', suffix: null);
  if (language == 'css') return (prefix: '/*', suffix: '*/');
  if (language == 'xml' || language == 'markdown') {
    return (prefix: '<!--', suffix: '-->');
  }
  return null;
}

typedef _CommentLine = ({int start, int end, String content});
typedef _CommentEdit = ({int start, int end, String text, bool shiftAtStart});

/// Toggle whole logical lines, keeping CRLF and selection orientation.
/// Comment all active lines when mixed, as Classic does. Skip blank lines in
/// multi-line selections. Reject unsafe nested block delimiters.
TextEditingValue? toggleMobileWorkspaceComment(
  TextEditingValue value, {
  required String path,
  int maxBytes = maxMobileWorkspaceTextEditBytes,
}) {
  final syntax = mobileWorkspaceCommentSyntax(path);
  if (syntax == null || !_validSelection(value)) return null;
  final text = value.text;
  final selection = value.selection;
  final index = MobileWorkspaceLineIndex(text);
  final first = index.lineAt(selection.start);
  var last = index.lineAt(selection.end);
  if (!selection.isCollapsed &&
      last > first &&
      selection.end == index.starts[last]) {
    last--;
  }
  final lines = <_CommentLine>[];
  for (var i = first; i <= last; i++) {
    var start = index.starts[i];
    var end = i + 1 < index.starts.length
        ? index.starts[i + 1] - 1
        : text.length;
    if (end > start &&
        text.codeUnitAt(end - 1) == 13 &&
        i + 1 < index.starts.length) {
      end--;
    }
    while (start < end &&
        (text.codeUnitAt(start) == 32 || text.codeUnitAt(start) == 9)) {
      start++;
    }
    if (start == end && first != last) continue;
    lines.add((start: start, end: end, content: text.substring(start, end)));
  }
  if (lines.isEmpty) return null;
  final prefix = syntax.prefix;
  final suffix = syntax.suffix;
  bool isCommented(_CommentLine line) =>
      line.content.startsWith(prefix) &&
      (suffix == null ||
          (line.content.trimRight().endsWith(suffix) &&
              line.content.trimRight().length >=
                  prefix.length + suffix.length));
  final uncomment = lines.every(isCommented);
  final edits = <_CommentEdit>[];
  for (final line in lines) {
    if (uncomment) {
      var prefixEnd = prefix.length;
      final content = line.content;
      if (suffix == null) {
        if (content.startsWith(' ', prefixEnd)) prefixEnd++;
        edits.add((
          start: line.start,
          end: line.start + prefixEnd,
          text: '',
          shiftAtStart: true,
        ));
      } else {
        final end = content.trimRight().length;
        var suffixStart = end - suffix.length;
        if (prefixEnd < suffixStart && content.startsWith(' ', prefixEnd)) {
          prefixEnd++;
        }
        if (suffixStart > prefixEnd &&
            content.codeUnitAt(suffixStart - 1) == 32) {
          suffixStart--;
        }
        edits.add((
          start: line.start,
          end: line.start + prefixEnd,
          text: '',
          shiftAtStart: true,
        ));
        edits.add((
          start: line.start + suffixStart,
          end: line.start + end,
          text: '',
          shiftAtStart: false,
        ));
      }
    } else if (suffix == null) {
      edits.add((
        start: line.start,
        end: line.start,
        text: line.content.isEmpty ? prefix : '$prefix ',
        shiftAtStart: true,
      ));
    } else {
      if (line.content.contains(prefix) ||
          line.content.contains(suffix) ||
          (prefix == '<!--' && line.content.contains('--'))) {
        throw const FormatException(
          'This selection contains block comment delimiters.',
        );
      }
      if (line.content.isEmpty) {
        edits.add((
          start: line.start,
          end: line.start,
          text: '$prefix$suffix',
          shiftAtStart: true,
        ));
      } else {
        edits.add((
          start: line.start,
          end: line.start,
          text: '$prefix ',
          shiftAtStart: true,
        ));
        edits.add((
          start: line.end,
          end: line.end,
          text: ' $suffix',
          shiftAtStart: false,
        ));
      }
    }
  }
  final delta = edits.fold<int>(
    0,
    (sum, edit) => sum + edit.text.length - (edit.end - edit.start),
  );
  if (utf8.encode(text).length + delta > maxBytes) {
    throw const FormatException('Comment would exceed the 256 KiB edit limit.');
  }
  final output = StringBuffer();
  var cursor = 0;
  for (final edit in edits) {
    output.write(text.substring(cursor, edit.start));
    output.write(edit.text);
    cursor = edit.end;
  }
  output.write(text.substring(cursor));
  int mapOffset(int offset) {
    var shift = 0;
    for (final edit in edits) {
      if (offset < edit.start) break;
      if (edit.start == edit.end &&
          offset == edit.start &&
          !edit.shiftAtStart) {
        break;
      }
      if (offset < edit.end) return edit.start + shift;
      shift += edit.text.length - (edit.end - edit.start);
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
