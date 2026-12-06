import 'dart:async';

import 'package:flutter/material.dart';

/// Scoped to a workspace/tab, not to the lifetime of its mounted composer.
/// The draft survives mode changes and tab switches while a write is pending.
class TerminalComposeDraft extends ChangeNotifier {
  TerminalComposeDraft([TextEditingValue? initial])
    : _value = (initial ?? TextEditingValue.empty).copyWith(
        composing: TextRange.empty,
      );

  TextEditingValue _value;
  TextEditingValue get value => _value;
  bool _sending = false;
  bool get sending => _sending;
  bool _unconfirmed = false;
  bool get unconfirmed => _unconfirmed;
  int _revision = 0;

  void update(TextEditingValue next) {
    next = next.copyWith(composing: TextRange.empty);
    if (next == value) return;
    if (next.text != value.text) _revision++;
    _value = next;
    notifyListeners();
  }

  Future<void> send(
    FutureOr<void> Function(String text, {required bool withEnter}) write, {
    required bool withEnter,
  }) async {
    if (sending || (value.text.isEmpty && !withEnter)) return;
    final text = value.text;
    final revision = _revision;
    _sending = true;
    notifyListeners();
    try {
      await write(text, withEnter: withEnter);
      if (_revision == revision) {
        _value = TextEditingValue.empty;
        _revision++;
      }
      _unconfirmed = false;
    } on Object {
      // Never automatically send the command again. A lost acknowledgement
      // cannot establish whether the terminal consumed its input.
      _unconfirmed = true;
    } finally {
      _sending = false;
      notifyListeners();
    }
  }
}
