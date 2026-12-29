import 'package:flutter/material.dart';

import 'management_colors.dart';

/// The words of a message, which can hold each recipient as one tag. A change
/// inside a tag takes all of it, so it never names somebody halfway.
class ManagementRoomDraft extends TextEditingController {
  /// In the order of the text.
  List<TextRange> _tags = const [];
  bool _lost = false;

  /// Each with the `@`.
  List<String> get tags => [for (final tag in _tags) tag.textInside(text)];

  /// The first one, or null without a tag.
  String? get tag => tags.firstOrNull;

  /// Whether a tag was deleted since the last time this was asked.
  bool takeLost() {
    final lost = _lost;
    _lost = false;
    return lost;
  }

  /// What is written beside the tags.
  String get untagged {
    var rest = value;
    for (final tag in _tags.reversed) {
      rest = _without(rest, _spaced(tag));
    }
    return rest.text;
  }

  /// With the space that was written after it.
  TextRange _spaced(TextRange tag) => TextRange(
    start: tag.start,
    end: tag.end < text.length && text[tag.end] == ' ' ? tag.end + 1 : tag.end,
  );

  /// Without the tags in front, which only address the message. Inside a
  /// sentence the names belong to the words, and then all of them stay, so
  /// each reader sees what is meant for whom.
  TextEditingValue get words {
    final end = _front;
    if (_tags.isEmpty || _tags.last.start > end) return value;
    int place(int offset) => offset <= end ? 0 : offset - end;
    return TextEditingValue(
      text: text.substring(end),
      selection: selection.isValid
          ? TextSelection(
              baseOffset: place(selection.baseOffset),
              extentOffset: place(selection.extentOffset),
            )
          : selection,
    );
  }

  /// Where the tags in front of everything end.
  int get _front {
    var end = 0;
    for (final tag in _tags) {
      if (text.substring(end, tag.start).trim().isNotEmpty) break;
      end = _spaced(tag).end;
    }
    return end;
  }

  /// Changes [words] and keeps the tags in front of them.
  set words(TextEditingValue next) {
    final front = text.length - words.text.length;
    final selection = next.selection;
    value = TextEditingValue(
      text: text.substring(0, front) + next.text,
      selection: selection.isValid
          ? TextSelection(
              baseOffset: front + selection.baseOffset,
              extentOffset: front + selection.extentOffset,
            )
          : TextSelection.collapsed(offset: front + next.text.length),
    );
  }

  /// Whether the caret is at or in a tag, where nobody else is looked for.
  bool get atTag =>
      selection.isValid &&
      _tags.any(
        (tag) =>
            selection.baseOffset > tag.start && selection.baseOffset <= tag.end,
      );

  /// Names [name] in place of what is between [start] and the caret, or in
  /// front of everything. Earlier tags go, unless this one is [added] to them.
  void address(String name, {int? start, bool added = false}) {
    var next = value;
    var from = start ?? (added ? _front : 0);
    var to = start == null ? from : selection.baseOffset;
    if (!added) {
      for (final old in _tags.reversed) {
        final gone = _spaced(old);
        next = _without(next, gone);
        final length = gone.end - gone.start;
        if (from >= gone.end) {
          from -= length;
          to -= length;
        }
      }
    }
    final after = next.text.substring(to);
    final tag = '@$name${after.startsWith(' ') ? '' : ' '}';
    final grown = tag.length - (to - from);
    _tags = [
      if (added)
        for (final old in _tags)
          if (old.end <= from) old,
      TextRange(start: from, end: from + name.length + 1),
      if (added)
        for (final old in _tags)
          if (old.start >= to) _moved(old, grown),
    ];
    final caret = next.selection.baseOffset;
    super.value = TextEditingValue(
      text: '${next.text.substring(0, from)}$tag$after',
      selection: TextSelection.collapsed(
        offset: start != null || !next.selection.isValid
            ? from + name.length + 2
            : caret >= from
            ? caret + grown
            : caret,
      ),
    );
  }

  static TextRange _moved(TextRange range, int by) =>
      TextRange(start: range.start + by, end: range.end + by);

  /// Takes the tags out without telling that they were deleted.
  void unaddress() {
    if (_tags.isEmpty) return;
    var next = value;
    for (final old in _tags.reversed) {
      next = _without(next, _spaced(old));
    }
    _tags = const [];
    super.value = next;
  }

  @override
  void clear() {
    _tags = const [];
    super.clear();
  }

  @override
  set value(TextEditingValue next) {
    if (_tags.isEmpty || next.text == text) {
      super.value = next;
      return;
    }
    final old = text;
    final now = next.text;
    final shortest = old.length < now.length ? old.length : now.length;
    var head = 0;
    while (head < shortest && old[head] == now[head]) {
      head++;
    }
    var tail = 0;
    while (tail < shortest &&
        old[old.length - 1 - tail] == now[now.length - 1 - tail]) {
      tail++;
    }
    final behindHead = tail > shortest - head ? shortest - head : tail;
    final kept = <TextRange>[];
    // What the change left of a tag goes too.
    final rests = <TextRange>[];
    for (final tag in _tags) {
      if (head >= tag.end) {
        kept.add(tag);
        continue;
      }
      if (tail >= old.length - tag.start) {
        kept.add(_moved(tag, now.length - old.length));
        continue;
      }
      _lost = true;
      final replaced =
          selection.isValid &&
          !selection.isCollapsed &&
          selection.start <= tag.start &&
          selection.end >= tag.end;
      if (replaced) continue;
      if (head > tag.start) rests.add(TextRange(start: tag.start, end: head));
      final behind = tag.end - (old.length - behindHead);
      if (behind > 0) {
        final from = now.length - behindHead;
        rests.add(TextRange(start: from, end: from + behind));
      }
    }
    var rest = next;
    for (final gone in rests.reversed) {
      rest = _without(rest, gone);
      for (final (index, tag) in kept.indexed) {
        if (tag.start >= gone.end) {
          kept[index] = _moved(tag, gone.start - gone.end);
        }
      }
    }
    _tags = kept;
    super.value = rest;
  }

  static TextEditingValue _without(TextEditingValue value, TextRange gone) {
    int place(int offset) => offset <= gone.start
        ? offset
        : offset >= gone.end
        ? offset - (gone.end - gone.start)
        : gone.start;
    final selection = value.selection;
    return TextEditingValue(
      text: gone.textBefore(value.text) + gone.textAfter(value.text),
      selection: selection.isValid
          ? TextSelection(
              baseOffset: place(selection.baseOffset),
              extentOffset: place(selection.extentOffset),
            )
          : selection,
    );
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    if (_tags.isEmpty) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    final composing = withComposing && value.isComposingRangeValid
        ? value.composing
        : TextRange.empty;
    final cuts = {
      0,
      for (final tag in _tags) ...[tag.start, tag.end],
      if (composing.isValid) ...[composing.start, composing.end],
      text.length,
    }.toList()..sort();
    return TextSpan(
      style: style,
      children: [
        for (var i = 1; i < cuts.length; i++)
          TextSpan(
            text: text.substring(cuts[i - 1], cuts[i]),
            style: TextStyle(
              color:
                  _tags.any(
                    (tag) => cuts[i - 1] >= tag.start && cuts[i] <= tag.end,
                  )
                  ? ManagementColors.link
                  : null,
              decoration:
                  composing.isValid &&
                      cuts[i - 1] >= composing.start &&
                      cuts[i] <= composing.end
                  ? TextDecoration.underline
                  : null,
            ),
          ),
      ],
    );
  }
}
