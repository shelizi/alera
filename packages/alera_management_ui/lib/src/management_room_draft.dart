import 'package:flutter/material.dart';

import 'management_colors.dart';

/// The words of a message, which can hold the recipient as one tag. A change
/// inside the tag takes all of it, so it never names somebody halfway.
class ManagementRoomDraft extends TextEditingController {
  TextRange? _tag;
  bool _lost = false;

  /// With the `@`, or null without a tag.
  String? get tag => _tag?.textInside(text);

  /// Whether the tag was deleted since the last time this was asked.
  bool takeLost() {
    final lost = _lost;
    _lost = false;
    return lost;
  }

  /// What is written beside the tag.
  String get untagged => switch (_tag) {
    final tag? => _without(value, _spaced(tag)).text,
    null => text,
  };

  /// With the space that was written after it.
  TextRange _spaced(TextRange tag) => TextRange(
    start: tag.start,
    end: tag.end < text.length && text[tag.end] == ' ' ? tag.end + 1 : tag.end,
  );

  /// Without a tag in front, which only addresses the message. Inside a
  /// sentence the name belongs to the words.
  TextEditingValue get words {
    final tag = _tag;
    if (tag == null || tag.textBefore(text).trim().isNotEmpty) return value;
    final end = _spaced(tag).end;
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

  /// Changes [words] and keeps the tag in front of them.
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

  /// Whether the caret is at or in the tag, where nobody else is looked for.
  bool get atTag {
    final tag = _tag;
    return tag != null &&
        selection.isValid &&
        selection.baseOffset > tag.start &&
        selection.baseOffset <= tag.end;
  }

  /// Names [name] in place of what is between [start] and the caret, or in
  /// front of everything. There is only one recipient, so an earlier tag goes.
  void address(String name, {int? start}) {
    var next = value;
    var from = start ?? 0;
    var to = start == null ? 0 : selection.baseOffset;
    if (_tag case final old?) {
      final gone = _spaced(old);
      next = _without(next, gone);
      final length = gone.end - gone.start;
      if (from >= gone.end) {
        from -= length;
        to -= length;
      }
    }
    final after = next.text.substring(to);
    final tag = '@$name';
    final caret = from + tag.length + 1;
    _tag = TextRange(start: from, end: from + tag.length);
    super.value = TextEditingValue(
      text:
          '${next.text.substring(0, from)}$tag'
          '${after.startsWith(' ') ? '' : ' '}$after',
      selection: TextSelection.collapsed(
        offset: start == null && next.selection.isValid
            ? next.selection.baseOffset + tag.length + 1
            : caret,
      ),
    );
  }

  /// Takes the tag out without telling that it was deleted.
  void unaddress() {
    final old = _tag;
    if (old == null) return;
    final gone = _spaced(old);
    _tag = null;
    super.value = _without(value, gone);
  }

  @override
  void clear() {
    _tag = null;
    super.clear();
  }

  @override
  set value(TextEditingValue next) {
    final tag = _tag;
    if (tag == null || next.text == text) {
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
    if (head >= tag.end) {
      super.value = next;
      return;
    }
    if (tail >= old.length - tag.start) {
      final moved = now.length - old.length;
      _tag = TextRange(start: tag.start + moved, end: tag.end + moved);
      super.value = next;
      return;
    }
    _tag = null;
    _lost = true;
    final replaced =
        selection.isValid &&
        !selection.isCollapsed &&
        selection.start <= tag.start &&
        selection.end >= tag.end;
    if (replaced) {
      super.value = next;
      return;
    }
    // What the change left of the tag goes too.
    if (tail > shortest - head) tail = shortest - head;
    var rest = next;
    final behind = tag.end - (old.length - tail);
    if (behind > 0) {
      final from = now.length - tail;
      rest = _without(rest, TextRange(start: from, end: from + behind));
    }
    if (head > tag.start) {
      rest = _without(rest, TextRange(start: tag.start, end: head));
    }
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
    final tag = _tag;
    if (tag == null) {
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
      tag.start,
      tag.end,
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
              color: cuts[i - 1] >= tag.start && cuts[i] <= tag.end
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
