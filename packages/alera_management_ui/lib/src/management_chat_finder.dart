import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_chat_find.dart';

/// The search in the shown conversation: what was found, and the earlier pages
/// that are read for it.
class ManagementChatFinder {
  ManagementChatFinder({
    required this.messages,
    required this.hasEarlier,
    required this.position,
    required this.canRead,
    required this.loadEarlier,
    required this.show,
    required this.changed,
    required this.alive,
  }) {
    text.addListener(search);
  }

  /// Those loaded of the conversation.
  final List<ManagementMessage> Function() messages;
  final bool Function() hasEarlier;

  /// Where earlier pages go on. It stays when nothing could be read.
  final int? Function() position;
  final bool Function() canRead;
  final Future<void> Function() loadEarlier;

  /// Scrolls to the message with this key.
  final void Function(String key) show;
  final void Function() changed;

  /// Whether the panel is still there.
  final bool Function() alive;

  final text = TextEditingController();
  final focus = FocusNode();
  bool isOpen = false;

  /// The key of the match that is shown.
  String? current;

  bool get readingEarlier => _readingEarlier;
  bool _readingEarlier = false;

  void open() {
    isOpen = true;
    changed();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!alive()) return;
      focus.requestFocus();
      text.selection = TextSelection(
        baseOffset: 0,
        extentOffset: text.text.length,
      );
    });
    unawaited(_readEarlier());
  }

  void close() {
    reset();
    changed();
  }

  /// For another conversation.
  void reset() {
    isOpen = false;
    current = null;
  }

  void step(int step) {
    final matches = managementFindMatches(messages(), text.text);
    if (matches.isEmpty) return;
    final at = matches.indexOf(current ?? '');
    current = matches[(at + step) % matches.length];
    changed();
    show(current!);
  }

  /// Keeps the match that is shown, or takes the newest one.
  void search() {
    if (!isOpen) return;
    final matches = managementFindMatches(messages(), text.text);
    if (!matches.contains(current)) {
      current = matches.lastOrNull;
      if (current case final found?) show(found);
    }
    changed();
    unawaited(_readEarlier());
  }

  /// A search covers the whole chat, so earlier pages are read for it.
  Future<void> _readEarlier() async {
    if (_readingEarlier) return;
    _readingEarlier = true;
    try {
      while (alive() &&
          isOpen &&
          canRead() &&
          text.text.trim().isNotEmpty &&
          hasEarlier()) {
        final before = position();
        await loadEarlier();
        if (!alive() || !isOpen) return;
        if (current == null) search();
        // Busy with something else, or the connection is gone for a moment.
        if (position() == before) {
          await Future<void>.delayed(const Duration(milliseconds: 400));
        }
      }
    } finally {
      _readingEarlier = false;
      if (alive()) changed();
    }
  }

  void dispose() {
    text.dispose();
    focus.dispose();
  }
}
