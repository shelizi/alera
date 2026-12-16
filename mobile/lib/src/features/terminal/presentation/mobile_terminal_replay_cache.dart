import 'package:alera_mobile/src/features/runtime/domain/terminal_snapshot_bytes.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart'
    show
        mobileTerminalLargeSnapshotMaxBytes,
        mobileTerminalLargeSnapshotTotalBytes;
import 'package:alera_mobile/src/features/terminal/domain/terminal_replay_safety_scanner.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:flutter/foundation.dart' show ChangeNotifier, visibleForTesting;
import 'package:xterm2/xterm.dart';

/// A small, bounded cache of already parsed *safe history*. No provider,
/// PTY subscription, controller, focus node or widget is retained here.
///
/// Complete, allowlisted display operations (including alternate screen,
/// cursor movement and mouse modes) can retain their actual parser state.
/// External effects, queries, timers, and incomplete streams cannot.
class MobileTerminalReplayCache extends ChangeNotifier {
  static const maxEntries = 8;
  static const maxSnapshotBytes = 512 * 1024;
  static const maxCellsPerEntry = 200000;
  static const maxTotalSnapshotBytes = 1024 * 1024;
  static const maxTotalCellUnits = 400000;
  // Independent large-entry tier: two ordinary large tabs can alternate
  // without evicting each other. Count deferred cells, not just visible rows.
  static const maxLargeSnapshotBytes = mobileTerminalLargeSnapshotMaxBytes;
  static const maxLargeEntries = 2;
  static const maxLargeCellUnits = 2 * 1024 * 1024;
  static const maxTotalLargeSnapshotBytes =
      mobileTerminalLargeSnapshotTotalBytes;
  static const maxTotalLargeCellUnits = 3 * 1024 * 1024;

  /// The extra mounted warm view uses the same conservative cell accounting
  /// as the detached large parser cache (including both screen buffers).
  static bool fitsWarmViewBudget(Terminal terminal) {
    final units = _measureCellUnits(terminal, maxCells: maxLargeCellUnits);
    return units != null && units <= maxLargeCellUnits;
  }

  final _entries = <Object, _ReplayCacheSlot>{};
  final _retiredSources = Expando<bool>();
  int _retainedBytes = 0;
  int _retainedCellUnits = 0;
  int _generation = 0;
  bool _disposed = false;

  int get generation => _generation;
  int get length => _entries.length;
  int get retainedBytes => _retainedBytes;
  int get retainedCellUnits => _retainedCellUnits;

  MobileTerminalReplayEntry? _remove(Object tabId) {
    final slot = _entries.remove(tabId);
    if (slot == null) return null;
    _retainedBytes -= slot.entry.snapshot.length;
    _retainedCellUnits -= slot.cellUnits;
    return slot.entry;
  }

  /// A bounded, non-interactive historical preview. This never lends the
  /// emulator to a view before the authenticated attachment is verified.
  String? previewText({
    required Object tabId,
    required Object? source,
    required String? sessionId,
  }) {
    final entry = _entries[tabId]?.entry;
    if (_disposed ||
        entry == null ||
        source == null ||
        _retiredSources[source] == true ||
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

  /// Large cold scans run in the parser worker, never a second main-isolate
  /// pass. The proof is accepted only for its complete exact input.
  static MobileTerminalReplayHistory? captureWorkerProof(
    TerminalSnapshotBytes bytes,
    Terminal terminal,
  ) {
    if (bytes.length <= maxSnapshotBytes ||
        bytes.length > maxLargeSnapshotBytes ||
        terminal is! MobileLazyTerminal ||
        !terminal.takeVerifiedReplayPrefix(bytes.length)) {
      return null;
    }
    return MobileTerminalReplayHistory._capture(bytes);
  }

  /// Retire an old entry or transfer its emulator after confirming identity,
  /// geometry and the exact byte prefix. The already scanned prefix never
  /// needs another ANSI/UTF-8 safety scan or copy on a hit.
  ({MobileTerminalReplayEntry? retained, MobileTerminalReplayHistory? history})
  prepare({
    required Object tabId,
    required Object? source,
    required String sessionId,
    required int? cols,
    required int? rows,
    required List<int> snapshot,
    bool allowReuse = true,
  }) {
    final entry = _remove(tabId);
    if (_disposed ||
        source == null ||
        _retiredSources[source] == true ||
        cols == null ||
        rows == null ||
        snapshot.isEmpty ||
        snapshot.length > maxLargeSnapshotBytes) {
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
      final scanner = TerminalReplaySafetyScanner(
        allowHistoricalEffects: entry.snapshot.length > maxSnapshotBytes,
      );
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
  /// after tab close, connection invalidation, or memory pressure.
  bool put(Object tabId, int generation, MobileTerminalReplayEntry entry) {
    if (_disposed ||
        generation != _generation ||
        _retiredSources[entry.source] == true ||
        entry.terminal.viewWidth != entry.cols ||
        entry.terminal.viewHeight != entry.rows ||
        entry.snapshot.length > maxLargeSnapshotBytes ||
        entry.terminal.synchronizedUpdateMode) {
      return false;
    }
    final large =
        entry.snapshot.length > maxSnapshotBytes ||
        (entry.terminal is MobileLazyTerminal &&
            (entry.terminal as MobileLazyTerminal).hasDeferredHistory);
    final cellUnits = _measureCellUnits(
      entry.terminal,
      maxCells: large ? maxLargeCellUnits : maxCellsPerEntry,
    );
    if (cellUnits == null ||
        cellUnits > (large ? maxLargeCellUnits : maxTotalCellUnits)) {
      return false;
    }
    final old = _remove(tabId);
    old?.terminal.dispose();
    entry.terminal.onOutput = null;
    entry.terminal.onResize = null;
    entry.terminal.onColorQuery = null;
    entry.terminal.onColorSchemeQuery = null;
    // Deny clipboard access even when no view is mounted.
    entry.terminal.onClipboardStore = (_, _) {};
    entry.terminal.onClipboardQuery = (_) => null;
    entry.terminal.clearListeners();
    _entries[tabId] = _ReplayCacheSlot(entry, cellUnits, large);
    _retainedBytes += entry.snapshot.length;
    _retainedCellUnits += cellUnits;
    _trimTier(false, maxEntries, maxTotalSnapshotBytes, maxTotalCellUnits);
    _trimTier(
      true,
      maxLargeEntries,
      maxTotalLargeSnapshotBytes,
      maxTotalLargeCellUnits,
    );
    while (_entries.length > maxEntries) {
      _remove(_entries.keys.first)!.terminal.dispose();
    }
    return true;
  }

  void _trimTier(bool large, int maxCount, int maxBytes, int maxUnits) {
    final keys = <Object>[];
    var bytes = 0;
    var units = 0;
    for (final item in _entries.entries) {
      if (item.value.large != large) continue;
      keys.add(item.key);
      bytes += item.value.entry.snapshot.length;
      units += item.value.cellUnits;
    }
    var i = 0;
    while (keys.length - i > maxCount || bytes > maxBytes || units > maxUnits) {
      final key = keys[i++];
      final slot = _entries[key]!;
      bytes -= slot.entry.snapshot.length;
      units -= slot.cellUnits;
      _remove(key)!.terminal.dispose();
    }
  }

  static int? _measureCellUnits(Terminal terminal, {required int maxCells}) {
    var cells = 0;
    var ringUnits = 0;
    for (final buffer in [terminal.mainBuffer, terminal.altBuffer]) {
      // Each backing cell has four 32-bit words. Count the larger of
      // allocated and logical width, plus an estimated 8-byte pointer for
      // every reserved ring slot (including empty ones).
      ringUnits += (buffer.lines.maxLength + 1) ~/ 2;
      for (var i = 0; i < buffer.lines.length; i++) {
        final line = buffer.lines[i];
        final allocated = line.data.length ~/ 4;
        cells += allocated > line.length ? allocated : line.length;
        if (cells > maxCells) return null;
      }
    }
    if (terminal is MobileLazyTerminal) {
      cells += terminal.deferredCellUnits(maxCells - cells);
      if (cells > maxCells) return null;
    }
    return cells + ringUnits;
  }

  /// Invalidate removed/replaced tabs without discarding other detached
  /// emulators. Bump the generation so an old active surface cannot reinsert
  /// an entry after the tab's ownership changed.
  void invalidateTabs(Iterable<Object> tabIds) {
    if (_disposed) return;
    final ids = tabIds.toSet();
    if (ids.isEmpty) return;
    _generation++;
    for (final id in ids) {
      _remove(id)?.terminal.dispose();
    }
    notifyListeners();
  }

  /// A disconnected client can never lend or retain another emulator.
  /// Retiring a source does not keep a strong reference to it.
  void invalidateSource(Object source, {bool retire = false}) {
    if (_disposed) return;
    if (retire) _retiredSources[source] = true;
    final ids = _entries.entries
        .where((item) => identical(item.value.entry.source, source))
        .map((item) => item.key)
        .toList();
    _generation++;
    for (final id in ids) {
      _remove(id)?.terminal.dispose();
    }
    notifyListeners();
  }

  /// Reconcile detached entries after reopening a workspace: tabs may have
  /// been closed or replaced on the Host while its route was absent.
  void reconcileWorkspace(
    String hostId,
    String workspaceId,
    Map<String, String?> sessions,
  ) {
    if (_disposed) return;
    final stale = <Object>[];
    for (final item in _entries.entries) {
      final key = item.key;
      if (key is (String, String, String) &&
          key.$1 == hostId &&
          key.$2 == workspaceId &&
          sessions[key.$3] != item.value.entry.sessionId) {
        stale.add(key);
      }
    }
    invalidateTabs(stale);
  }

  void _clearEntries() {
    _generation++;
    for (final slot in _entries.values) {
      slot.entry.terminal.dispose();
    }
    _entries.clear();
    _retainedBytes = 0;
    _retainedCellUnits = 0;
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

class _ReplayCacheSlot {
  const _ReplayCacheSlot(this.entry, this.cellUnits, this.large);
  final MobileTerminalReplayEntry entry;
  final int cellUnits;
  final bool large;
}

class MobileTerminalReplayEntry {
  const MobileTerminalReplayEntry({
    required this.source,
    required this.sessionId,
    required this.cols,
    required this.rows,
    required this.snapshot,
    required this.terminal,
    this.scrollAnchor,
  });

  final Object source;
  final String sessionId;
  final int cols;
  final int rows;
  final MobileTerminalReplayHistory snapshot;
  final Terminal terminal;
  final MobileTerminalScrollAnchor? scrollAnchor;
}

/// A weak anchor into the exact retained main buffer, not a guessed offset
/// into a different snapshot. The line may move as new output appends or the
/// bounded ring drops older lines. If it no longer exists, follow the tail.
class MobileTerminalScrollAnchor {
  MobileTerminalScrollAnchor._(
    this._line,
    this._fraction,
    this._cols,
    this._rows,
    this._scrollGeneration,
  );

  final WeakReference<BufferLine> _line;
  final double _fraction;
  final int _cols;
  final int _rows;
  final int _scrollGeneration;

  static MobileTerminalScrollAnchor? capture(
    Terminal terminal,
    double pixels,
    double maxExtent,
    double viewport,
  ) {
    if (terminal.isUsingAltBuffer ||
        !pixels.isFinite ||
        !maxExtent.isFinite ||
        !viewport.isFinite ||
        maxExtent <= 1 ||
        pixels >= maxExtent - 1 ||
        pixels < 0) {
      return null;
    }
    final lines = terminal.mainBuffer.lines;
    if (lines.length == 0) return null;
    final lineHeight = (maxExtent + viewport) / lines.length;
    if (!lineHeight.isFinite || lineHeight <= 0) return null;
    final row = pixels / lineHeight;
    final index = row.floor();
    if (index < 0 || index >= lines.length) return null;
    return MobileTerminalScrollAnchor._(
      WeakReference(lines[index]),
      row - index,
      terminal.viewWidth,
      terminal.viewHeight,
      terminal.mainBuffer.forceScrollToBottomGeneration,
    );
  }

  double? resolve(Terminal terminal, double maxExtent, double viewport) {
    if (terminal.isUsingAltBuffer ||
        terminal.viewWidth != _cols ||
        terminal.viewHeight != _rows ||
        terminal.mainBuffer.forceScrollToBottomGeneration !=
            _scrollGeneration ||
        !maxExtent.isFinite ||
        !viewport.isFinite ||
        maxExtent <= 0) {
      return null;
    }
    final line = _line.target;
    final lines = terminal.mainBuffer.lines;
    if (line == null ||
        !line.attached ||
        line.index < 0 ||
        line.index >= lines.length ||
        !identical(lines[line.index], line)) {
      return null;
    }
    final lineHeight = (maxExtent + viewport) / lines.length;
    if (!lineHeight.isFinite || lineHeight <= 0) return null;
    return ((line.index + _fraction) * lineHeight).clamp(0.0, maxExtent);
  }
}

/// An immutable byte-exact proof stored as bounded independent chunks.
/// No caller-owned writable buffers are retained. Keeping verified chunks
/// means extending a small suffix does not allocate/copy a large prefix.
/// Periodic compaction prevents unbounded metadata or fragmented comparisons.
class MobileTerminalReplayHistory {
  MobileTerminalReplayHistory._(this._bytes);

  static const maxChunks = TerminalSnapshotBytes.maxChunks;
  final TerminalSnapshotBytes _bytes;
  int get length => _bytes.length;

  static MobileTerminalReplayHistory _capture(List<int> bytes) =>
      MobileTerminalReplayHistory._(TerminalSnapshotBytes.copyOf(bytes));

  bool _matchesPrefix(List<int> bytes) => _bytes.isPrefixOf(bytes);

  /// [next] includes this history as its leading bytes. A longer value keeps
  /// the shared prefix and returns only the new tail in the same proof.
  MobileTerminalReplayHistory? extendedWith(List<int> next) {
    if (next.length < length || !_bytes.isPrefixOf(next)) return null;
    if (next.length == length) return this;
    if (next.length > MobileTerminalReplayCache.maxLargeSnapshotBytes) {
      return null;
    }
    return _appendRange(next, length);
  }

  MobileTerminalReplayHistory _appendRange(List<int> bytes, int start) {
    final added = bytes.length - start;
    if (added == 0) return this;
    if (added > MobileTerminalReplayCache.maxLargeSnapshotBytes - length) {
      throw StateError('Terminal replay history exceeds its byte budget.');
    }
    // The confirmed transport bytes already own an immutable full snapshot.
    // Reuse the same object, rather than keeping a parallel copy for the UI.
    if (start == length && bytes is TerminalSnapshotBytes) {
      return MobileTerminalReplayHistory._(bytes);
    }
    return MobileTerminalReplayHistory._(
      _bytes.append(start == 0 ? bytes : bytes.sublist(start)),
    );
  }

  /// Only called for incrementally validated and fully drained live bytes.
  MobileTerminalReplayHistory appendVerifiedLive(List<int> bytes) =>
      _appendRange(bytes, 0);

  @visibleForTesting
  int get debugChunkCount => _bytes.debugChunkCount;

  @visibleForTesting
  int debugSharedPrefixBytes(MobileTerminalReplayHistory other) =>
      _bytes.debugSharedPrefixBytes(other._bytes);
}
