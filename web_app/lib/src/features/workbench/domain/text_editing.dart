import 'dart:math' as math;

import 'package:flutter/services.dart';

/// What the keys of a code editor do to its text. Each returns null when there
/// is nothing to do.
abstract final class TextEditing {
  static int _lineStart(String text, int at) =>
      at == 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;

  static int _lineEnd(String text, int at) {
    final end = text.indexOf('\n', at);
    return end < 0 ? text.length : end;
  }

  static TextEditingValue _insert(TextEditingValue value, String inserted) =>
      TextEditingValue(
        text:
            value.selection.textBefore(value.text) +
            inserted +
            value.selection.textAfter(value.text),
        selection: .collapsed(offset: value.selection.start + inserted.length),
      );

  /// The selected lines, without a last one that is only touched at its start.
  static (int, int) _lines(TextEditingValue value) {
    final TextSelection(:start, :end) = value.selection;
    final last = end > start && value.text[end - 1] == '\n' ? end - 1 : end;
    return (_lineStart(value.text, start), _lineEnd(value.text, last));
  }

  static TextEditingValue _changeLines(
    TextEditingValue value,
    String Function(String line) change,
  ) {
    final (start, end) = _lines(value);
    final lines = value.text.substring(start, end).split('\n');
    final changed = [for (final line in lines) change(line)];
    final text = value.text.replaceRange(start, end, changed.join('\n'));
    final selection = value.selection;
    if (selection.isCollapsed) {
      final moved = changed.single.length - lines.single.length;
      return TextEditingValue(
        text: text,
        selection: .collapsed(offset: math.max(start, selection.start + moved)),
      );
    }
    return TextEditingValue(
      text: text,
      selection: TextSelection(
        baseOffset: start,
        extentOffset: end + text.length - value.text.length,
      ),
    );
  }

  /// Tab: indents the selected lines, or inserts one step.
  static TextEditingValue? indent(TextEditingValue value, String step) {
    if (!value.selection.isValid) return null;
    return value.selection.textInside(value.text).contains('\n')
        ? _changeLines(value, (line) => line.isEmpty ? line : '$step$line')
        : _insert(value, step);
  }

  /// Shift and Tab: takes one step away from every selected line.
  static TextEditingValue? outdent(TextEditingValue value, String step) {
    if (!value.selection.isValid) return null;
    return _changeLines(value, (line) {
      if (line.startsWith('\t')) return line.substring(1);
      var spaces = 0;
      while (spaces < math.max(2, step.length) &&
          spaces < line.length &&
          line[spaces] == ' ') {
        spaces++;
      }
      return line.substring(spaces);
    });
  }

  /// Enter: starts the next line where this one starts, and one step further
  /// after an opening bracket.
  static TextEditingValue? newLine(TextEditingValue value, String step) {
    if (!value.selection.isValid) return null;
    final at = value.selection.start;
    final line = value.text.substring(_lineStart(value.text, at), at);
    final indent = line.substring(0, line.length - line.trimLeft().length);
    final trimmed = line.trimRight();
    final opens =
        trimmed.isNotEmpty && '{[('.contains(trimmed[trimmed.length - 1]);
    final after = value.selection.textAfter(value.text);
    if (opens && after.isNotEmpty && '}])'.contains(after[0])) {
      final inserted = _insert(value, '\n$indent$step\n$indent');
      return inserted.copyWith(
        selection: .collapsed(
          offset: inserted.selection.start - indent.length - 1,
        ),
      );
    }
    return _insert(value, '\n$indent${opens ? step : ''}');
  }

  /// Turns the selected lines into comments, or back when all of them are.
  static TextEditingValue? toggleComment(
    TextEditingValue value,
    String? marker,
  ) {
    if (marker == null || !value.selection.isValid) return null;
    final (start, end) = _lines(value);
    final lines = value.text
        .substring(start, end)
        .split('\n')
        .where((line) => line.trim().isNotEmpty);
    if (lines.isEmpty) return null;
    if (lines.every((line) => line.trimLeft().startsWith(marker))) {
      return _changeLines(value, (line) {
        final at = line.indexOf(marker);
        if (at < 0) return line;
        final rest = line.substring(at + marker.length);
        return line.substring(0, at) +
            (rest.startsWith(' ') ? rest.substring(1) : rest);
      });
    }
    final column = lines
        .map((line) => line.length - line.trimLeft().length)
        .reduce(math.min);
    return _changeLines(
      value,
      (line) => line.trim().isEmpty
          ? line
          : '${line.substring(0, column)}$marker ${line.substring(column)}',
    );
  }

  /// Moves the selected lines above or below their neighbor.
  static TextEditingValue? moveLines(
    TextEditingValue value, {
    required bool up,
  }) {
    if (!value.selection.isValid) return null;
    final text = value.text;
    final (start, end) = _lines(value);
    if (up ? start == 0 : end == text.length) return null;
    final lines = text.substring(start, end);
    final int by;
    final String moved;
    if (up) {
      final above = _lineStart(text, start - 1);
      by = above - start;
      moved = text.replaceRange(
        above,
        end,
        '$lines\n${text.substring(above, start - 1)}',
      );
    } else {
      final below = _lineEnd(text, end + 1);
      by = below - end;
      moved = text.replaceRange(
        start,
        below,
        '${text.substring(end + 1, below)}\n$lines',
      );
    }
    int shift(int offset) => (offset + by).clamp(0, moved.length);
    return TextEditingValue(
      text: moved,
      selection: TextSelection(
        baseOffset: shift(value.selection.baseOffset),
        extentOffset: shift(value.selection.extentOffset),
      ),
    );
  }

  /// How a line of a file at [path] is made a comment. Null where only blocks
  /// can be.
  static String? commentMarker(String path) {
    final name = path.split('/').last.toLowerCase();
    if (const {'dockerfile', 'makefile', '.gitignore', '.env'}.contains(name)) {
      return '#';
    }
    return switch (name.split('.').last) {
      'py' ||
      'rb' ||
      'sh' ||
      'bash' ||
      'zsh' ||
      'yaml' ||
      'yml' ||
      'toml' ||
      'ps1' ||
      'pl' ||
      'r' ||
      'tf' ||
      'ini' ||
      'conf' => '#',
      'sql' || 'lua' || 'hs' => '--',
      'html' ||
      'xml' ||
      'svg' ||
      'md' ||
      'css' ||
      'json' ||
      'txt' ||
      'csv' => null,
      _ => '//',
    };
  }
}
