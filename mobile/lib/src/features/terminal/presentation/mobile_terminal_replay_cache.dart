import 'dart:typed_data';

import 'package:alera_mobile/src/features/terminal/domain/terminal_replay_safety_scanner.dart';
import 'package:flutter/foundation.dart' show ChangeNotifier;
import 'package:xterm2/xterm.dart';

/// A small, route-owned cache of already parsed *safe history*. No provider,
/// PTY subscription, controller, focus node or widget is retained here.
///
/// Complete, allowlisted display operations (including alternate screen,
/// cursor movement and mouse modes) can retain their actual parser state.
/// External effects, queries, timers, and incomplete streams cannot.
class MobileTerminalReplayCache extends ChangeNotifier {
  static const maxEntries = 2;
  static const maxSnapshotBytes = 512 * 1024;
  static const maxCellsPerEntry = 200000;

  final _entries = <String, MobileTerminalReplayEntry>{};
  int _generation = 0;
  bool _disposed = false;

  int get generation => _generation;
  int get length => _entries.length;

  /// A bounded, non-interactive historical preview. This never lends the
  /// emulator to a view before the authenticated attachment is verified.
  String? previewText({
    required String tabId,
    required Object? source,
    required String? sessionId,
  }) {
    final entry = _entries[tabId];
    if (_disposed ||
        entry == null ||
        source == null ||
        !identical(entry.source, source) ||
        entry.sessionId != sessionId) {
      return null;
    }
    // A TUI's inactive main buffer is not the currently displayed screen.
    final lines = entry.terminal.buffer.lines;
    final visibleRows = entry.rows < 64 ? entry.rows : 64;
    final start = lines.length > visibleRows ? lines.length - visibleRows : 0;
    final result = <String>[];
    for (var row = start; row < lines.length; row++) {
      final line = lines[row];
      final end = line.length < 120 ? line.length : 120;
      // Plain text has no terminal palette. Omit concealed lines entirely.
      var concealed = false;
      for (var col = 0; col < end; col++) {
        if ((line.getAttributes(col) & CellAttr.invisible) != 0 ||
            (line.getForeground(col) != 0 &&
                line.getForeground(col) == line.getBackground(col))) {
          concealed = true;
          break;
        }
      }
      result.add(
        concealed
            ? ''
            : String.fromCharCodes(line.getText(0, end).runes.take(240)),
      );
    }
    while (result.isNotEmpty && result.last.trim().isEmpty) {
      result.removeLast();
    }
    if (result.isEmpty) return null;
    return result.skip(result.length > 12 ? result.length - 12 : 0).join('\n');
  }

  /// A complete, small snapshot must pass the same incremental scanner as
  /// live output. No decoded copy or regular expression is needed.
  static bool isReplaySafe(List<int> bytes) {
    if (bytes.isEmpty || bytes.length > maxSnapshotBytes) return false;
    final scanner = TerminalReplaySafetyScanner();
    return scanner.add(bytes) && scanner.isComplete;
  }

  /// Copy once, so the proof remains immutable even for a legacy/fake client.
  static Uint8List? capture(List<int> bytes) => isReplaySafe(bytes)
      ? Uint8List.fromList(bytes).asUnmodifiableView()
      : null;

  MobileTerminalReplayEntry? take({
    required String tabId,
    required Object? source,
    required String sessionId,
    required int? cols,
    required int? rows,
    required Uint8List? snapshot,
  }) {
    final entry = _entries.remove(tabId);
    if (entry == null) return null;
    if (!_disposed &&
        source != null &&
        identical(source, entry.source) &&
        sessionId == entry.sessionId &&
        cols == entry.cols &&
        rows == entry.rows &&
        snapshot != null &&
        snapshot.length >= entry.snapshot.length &&
        _startsWith(snapshot, entry.snapshot)) {
      return entry;
    }
    entry.terminal.dispose();
    return null;
  }

  static bool _startsWith(Uint8List bytes, Uint8List prefix) {
    if (identical(bytes, prefix)) return true;
    for (var i = 0; i < prefix.length; i++) {
      if (bytes[i] != prefix[i]) return false;
    }
    return true;
  }

  /// Ownership transfers only on success. An old surface cannot reinsert
  /// after workspace close, connection invalidation, or route disposal.
  bool put(String tabId, int generation, MobileTerminalReplayEntry entry) {
    if (_disposed ||
        generation != _generation ||
        entry.terminal.viewWidth != entry.cols ||
        entry.terminal.viewHeight != entry.rows ||
        entry.snapshot.length > maxSnapshotBytes ||
        !_withinCellBudget(entry.terminal)) {
      return false;
    }
    final old = _entries.remove(tabId);
    old?.terminal.dispose();
    entry.terminal.onOutput = null;
    entry.terminal.onResize = null;
    entry.terminal.onColorQuery = null;
    entry.terminal.onColorSchemeQuery = null;
    // Deny clipboard access even when no view is mounted.
    entry.terminal.onClipboardStore = (_, _) {};
    entry.terminal.onClipboardQuery = (_) => null;
    entry.terminal.clearListeners();
    _entries[tabId] = entry;
    while (_entries.length > maxEntries) {
      _entries.remove(_entries.keys.first)!.terminal.dispose();
    }
    return true;
  }

  static bool _withinCellBudget(Terminal terminal) {
    var cells = 0;
    for (final buffer in [terminal.mainBuffer, terminal.altBuffer]) {
      // Count allocated line widths, not just the current view width:
      // reflowed/compacted scrollback may have different line lengths.
      for (var i = 0; i < buffer.lines.length; i++) {
        cells += buffer.lines[i].length;
        if (cells > maxCellsPerEntry) return false;
      }
    }
    return true;
  }

  void _clearEntries() {
    _generation++;
    for (final entry in _entries.values) {
      entry.terminal.dispose();
    }
    _entries.clear();
  }

  void clear() {
    if (_disposed) return;
    _clearEntries();
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _clearEntries();
    super.dispose();
  }
}

class MobileTerminalReplayEntry {
  const MobileTerminalReplayEntry({
    required this.source,
    required this.sessionId,
    required this.cols,
    required this.rows,
    required this.snapshot,
    required this.terminal,
  });

  final Object source;
  final String sessionId;
  final int cols;
  final int rows;
  final Uint8List snapshot;
  final Terminal terminal;
}
