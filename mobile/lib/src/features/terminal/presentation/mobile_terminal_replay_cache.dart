import 'dart:typed_data';

import 'package:alera_mobile/src/features/terminal/domain/terminal_replay_safety_scanner.dart';
import 'package:flutter/foundation.dart' show ChangeNotifier, visibleForTesting;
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

  /// Copy only once at the initial safe boundary, even for mutable legacy
  /// or fake clients. Later matches extend the immutable proof by suffix.
  static MobileTerminalReplayHistory? capture(List<int> bytes) =>
      isReplaySafe(bytes) ? MobileTerminalReplayHistory._capture(bytes) : null;

  /// Retire an old entry or transfer its emulator after confirming identity,
  /// geometry and the exact byte prefix. The already scanned prefix never
  /// needs another ANSI/UTF-8 safety scan or copy on a hit.
  ({MobileTerminalReplayEntry? retained, MobileTerminalReplayHistory? history})
  prepare({
    required String tabId,
    required Object? source,
    required String sessionId,
    required int? cols,
    required int? rows,
    required List<int> snapshot,
    bool allowReuse = true,
  }) {
    final entry = _entries.remove(tabId);
    if (_disposed ||
        source == null ||
        cols == null ||
        rows == null ||
        snapshot.isEmpty ||
        snapshot.length > maxSnapshotBytes) {
      entry?.terminal.dispose();
      return (retained: null, history: null);
    }
    if (allowReuse &&
        entry != null &&
        identical(source, entry.source) &&
        sessionId == entry.sessionId &&
        cols == entry.cols &&
        rows == entry.rows &&
        entry.snapshot._matchesPrefix(snapshot)) {
      // A complete cached prefix ends at ground state. A fresh scanner can
      // therefore start at its exact boundary, without a temporary slice.
      final scanner = TerminalReplaySafetyScanner();
      if (scanner.add(snapshot, start: entry.snapshot.length) &&
          scanner.isComplete) {
        return (
          retained: entry,
          history: entry.snapshot._appendRange(snapshot, entry.snapshot.length),
        );
      }
      // The prefix matched but the suffix is unsafe. A full safety scan
      // cannot make it safe; the caller still replays the entire snapshot.
      entry.terminal.dispose();
      return (retained: null, history: null);
    }
    entry?.terminal.dispose();
    return (retained: null, history: capture(snapshot));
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
  final MobileTerminalReplayHistory snapshot;
  final Terminal terminal;
}

/// An immutable byte-exact proof stored as bounded independent chunks.
/// No caller-owned writable buffers are retained. Keeping verified chunks
/// means extending a small suffix does not allocate/copy a large prefix.
/// Periodic compaction prevents unbounded metadata or fragmented comparisons.
class MobileTerminalReplayHistory {
  MobileTerminalReplayHistory._(this._chunks, this.length);

  static const maxChunks = 16;
  final List<Uint8List> _chunks;
  final int length;

  static Uint8List _copyRange(List<int> bytes, int start) => (Uint8List(
    bytes.length - start,
  )..setRange(0, bytes.length - start, bytes, start)).asUnmodifiableView();

  static MobileTerminalReplayHistory _capture(List<int> bytes) =>
      MobileTerminalReplayHistory._([_copyRange(bytes, 0)], bytes.length);

  bool _matchesPrefix(List<int> bytes) {
    if (bytes.length < length) return false;
    var offset = 0;
    for (final chunk in _chunks) {
      for (var i = 0; i < chunk.length; i++) {
        if (chunk[i] != bytes[offset + i]) return false;
      }
      offset += chunk.length;
    }
    return true;
  }

  MobileTerminalReplayHistory _appendRange(List<int> bytes, int start) {
    final added = bytes.length - start;
    if (added == 0) return this;
    if (added > MobileTerminalReplayCache.maxSnapshotBytes - length) {
      throw StateError('Terminal replay history exceeds its byte budget.');
    }
    final total = length + added;
    if (_chunks.length < maxChunks) {
      return MobileTerminalReplayHistory._([
        ..._chunks,
        _copyRange(bytes, start),
      ], total);
    }
    final compact = Uint8List(total);
    var offset = 0;
    for (final chunk in _chunks) {
      compact.setAll(offset, chunk);
      offset += chunk.length;
    }
    compact.setRange(offset, total, bytes, start);
    return MobileTerminalReplayHistory._([compact.asUnmodifiableView()], total);
  }

  /// Only the surface that has already incrementally validated these live
  /// bytes and drained its output queue calls this at ownership transfer.
  MobileTerminalReplayHistory appendVerifiedLive(List<int> bytes) =>
      _appendRange(bytes, 0);

  @visibleForTesting
  int get debugChunkCount => _chunks.length;

  @visibleForTesting
  int debugSharedPrefixBytes(MobileTerminalReplayHistory other) {
    var count = 0;
    for (var i = 0; i < _chunks.length && i < other._chunks.length; i++) {
      if (!identical(_chunks[i], other._chunks[i])) break;
      count += _chunks[i].length;
    }
    return count;
  }
}
