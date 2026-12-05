import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:flutter/services.dart';

const mobileSelectionOccurrenceDebounce = Duration(milliseconds: 120);
const maxMobileSelectionOccurrences = 400;
const maxMobileSelectedCodeUnits = 64;
const maxMobileOccurrenceLineCodeUnits = 16 * 1024;
const mobileOccurrenceLargeFileCodeUnits = 64 * 1024;
const mobileOccurrenceLineRadius = 160;

typedef MobileOccurrenceRange = ({int start, int end});

final _identifier = RegExp(r'^[_$\p{L}][_$\p{L}\p{N}]*$', unicode: true);
final _identifierPart = RegExp(r'^[_$\p{L}\p{N}]$', unicode: true);

bool _high(int unit) => unit >= 0xd800 && unit <= 0xdbff;
bool _low(int unit) => unit >= 0xdc00 && unit <= 0xdfff;

bool _scalarBoundary(String text, int offset) =>
    offset == 0 ||
    offset == text.length ||
    !(_high(text.codeUnitAt(offset - 1)) && _low(text.codeUnitAt(offset)));

bool _partAt(String text, int offset, int lineEnd) {
  if (offset >= lineEnd) return false;
  final end =
      offset + 1 < lineEnd &&
          _high(text.codeUnitAt(offset)) &&
          _low(text.codeUnitAt(offset + 1))
      ? offset + 2
      : offset + 1;
  return _identifierPart.hasMatch(text.substring(offset, end));
}

bool _partBefore(String text, int offset, int lineStart) {
  if (offset <= lineStart) return false;
  final start =
      offset - 2 >= lineStart &&
          _low(text.codeUnitAt(offset - 1)) &&
          _high(text.codeUnitAt(offset - 2))
      ? offset - 2
      : offset - 1;
  return _identifierPart.hasMatch(text.substring(start, offset));
}

bool mobileOccurrenceSelectionEligible(TextEditingValue value) {
  final selection = value.selection;
  return selection.isValid &&
      !selection.isCollapsed &&
      selection.end <= value.text.length &&
      selection.end - selection.start <= maxMobileSelectedCodeUnits &&
      !(value.isComposingRangeValid && !value.composing.isCollapsed);
}

/// Classic-style case-sensitive selected identifier or phrase highlighting.
/// Search only logical lines, preserve UTF-16 offsets, skip giant lines, and
/// limit large documents to the nearby line window. No regex is built from
/// user input and no occurrence changes selection, query, or draft text.
List<MobileOccurrenceRange> mobileWorkspaceSelectedOccurrences(
  TextEditingValue value,
  MobileWorkspaceLineIndex index, {
  int maxMatches = maxMobileSelectionOccurrences,
}) {
  if (!mobileOccurrenceSelectionEligible(value) ||
      maxMatches <= 0 ||
      index.textLength != value.text.length) {
    return const [];
  }
  final text = value.text;
  final selection = value.selection;
  if (!_scalarBoundary(text, selection.start) ||
      !_scalarBoundary(text, selection.end)) {
    return const [];
  }
  final selectedLine = index.lineAt(selection.start);
  int endOfLine(int line) {
    var end = line + 1 < index.starts.length
        ? index.starts[line + 1] - 1
        : text.length;
    if (end > index.starts[line] && text.codeUnitAt(end - 1) == 13) {
      end--;
    }
    return end;
  }

  final start = index.starts[selectedLine];
  final end = endOfLine(selectedLine);
  if (selection.end > end || end - start > maxMobileOccurrenceLineCodeUnits) {
    return const [];
  }
  final selected = text.substring(selection.start, selection.end);
  if (selected.trim().isEmpty) return const [];
  final identifier = _identifier.hasMatch(selected);
  if (identifier &&
      (_partBefore(text, selection.start, start) ||
          _partAt(text, selection.end, end))) {
    return const [];
  }
  if (!identifier && selected.runes.length < 2) return const [];

  final large = text.length > mobileOccurrenceLargeFileCodeUnits;
  final first = large
      ? (selectedLine - mobileOccurrenceLineRadius).clamp(
          0,
          index.starts.length - 1,
        )
      : 0;
  final last = large
      ? (selectedLine + mobileOccurrenceLineRadius).clamp(
          0,
          index.starts.length - 1,
        )
      : index.starts.length - 1;
  final cap = maxMatches.clamp(0, maxMobileSelectionOccurrences);
  final ranges = <MobileOccurrenceRange>[];
  for (var line = first; line <= last; line++) {
    final lineStart = index.starts[line];
    final lineEnd = endOfLine(line);
    if (lineEnd - lineStart > maxMobileOccurrenceLineCodeUnits ||
        lineEnd - lineStart < selected.length) {
      continue;
    }
    // Scope indexOf to this line. Searching the remainder of the document
    // for each nonmatching line would turn sparse searches quadratic.
    final source = text.substring(lineStart, lineEnd);
    var next = 0;
    while (next <= source.length - selected.length) {
      final found = source.indexOf(selected, next);
      if (found < 0) break;
      final from = lineStart + found;
      final to = from + selected.length;
      next = found + selected.length;
      if (identifier &&
          (_partBefore(text, from, lineStart) || _partAt(text, to, lineEnd))) {
        continue;
      }
      if (from == selection.start && to == selection.end) continue;
      ranges.add((start: from, end: to));
      if (ranges.length == cap) return List.unmodifiable(ranges);
    }
  }
  return List.unmodifiable(ranges);
}
