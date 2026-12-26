import 'package:flutter/widgets.dart';

/// Walks through what was sent before. What was being written comes back after
/// the newest entry.
class ManagementRecall {
  List<String> _entries = const [];

  /// The entry in the composer, or null while nothing is recalled.
  int? _at;
  String _kept = '';

  void reset() => _at = null;

  /// Whether the key belonged to it. [sent] is read oldest first.
  bool step(
    TextEditingController draft,
    int step,
    Iterable<String> Function() sent,
  ) {
    var at = _at;
    // A changed text is a new draft.
    if (at != null && draft.text != _entries[at]) at = _at = null;
    if (at == null) {
      final caret = draft.selection;
      final atStart =
          draft.text.isEmpty || caret.isCollapsed && caret.baseOffset == 0;
      if (step > 0 || !atStart) return false;
      _entries = [];
      for (final text in sent()) {
        if (text.trim().isNotEmpty && _entries.lastOrNull != text) {
          _entries.add(text);
        }
      }
      if (_entries.isEmpty) return false;
      _kept = draft.text;
      at = _entries.length;
    }
    final next = at + step;
    if (next < 0) return true;
    _at = next < _entries.length ? next : null;
    final text = _at == null ? _kept : _entries[next];
    draft.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    return true;
  }
}
